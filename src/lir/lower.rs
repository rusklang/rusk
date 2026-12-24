mod arguments;
mod arithmetic;
mod comparison;
mod control;
mod decimal;
mod initialization;
mod input;
mod integer;
mod option;
mod output;
mod paths;
mod patterns;
mod statements;
mod storage;
mod values;
mod vector;

use self::control::LoopTargets;
use self::storage::Storage;

use self::arithmetic::{DivisionResult, ShiftDirection};
use super::{
    BasicBlock, BinaryOp, BlockId, CallArgument, CharOperand, CheckedOp, Function, FunctionId,
    LocalId, Operand, Operation, Program, RuntimeError, Terminator, Type, integer_output,
};
use crate::hir;

pub(crate) fn lower(
    hir: &hir::Program,
    sources: &crate::source::SourceFiles,
) -> Result<Program, String> {
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Lir);
    let storage = Storage::new(hir);
    let integer_output = FunctionId(hir.functions.len());
    let (entry, mut needs_integer_output) = lower_body(
        &storage,
        &hir.locals,
        &hir.statements,
        &[],
        None,
        integer_output,
        hir.interactive,
    )
    .map_err(|(p, msg)| p.diagnostic(sources, msg))?;
    let mut functions = Vec::with_capacity(hir.functions.len());
    for (function, borrowed) in hir.functions.iter().zip(&storage.borrowed) {
        let abi: Vec<_> = function
            .ref_parameters
            .iter()
            .zip(borrowed)
            .map(|(r, b)| *r || *b)
            .collect();
        let (mut lowered, writes_integer) = lower_body(
            &storage,
            &function.locals,
            &function.statements,
            &abi,
            function.result.as_ref().map(|t| storage.ty(t)),
            integer_output,
            hir.interactive,
        )
        .map_err(|(p, msg)| p.diagnostic(sources, msg))?;
        needs_integer_output |= writes_integer;
        lowered.track_caller = function.track_caller;
        lowered.borrowed_parameters.clone_from(borrowed);
        functions.push(lowered);
    }
    if needs_integer_output {
        functions.extend(integer_output::functions(FunctionId(integer_output.0 + 1)));
    }
    let records = storage.finish(sources)?;
    Ok(Program {
        entry,
        functions,
        records,
    })
}

fn lower_body(
    storage: &Storage,
    locals: &[hir::Type],
    statements: &[hir::Statement],
    ref_parameters: &[bool],
    return_type: Option<Type>,
    integer_output: FunctionId,
    interactive: bool,
) -> Result<(Function, bool), (crate::source::Position, String)> {
    let mut body = FunctionLowering {
        storage,
        interactive,
        named_locals: locals.len(),
        nested_places: Vec::new(),
        locals: locals.iter().map(|t| storage.ty(t)).collect(),
        blocks: vec![None],
        active_block: BlockId(0),
        loops: Vec::new(),
        operations: Vec::new(),
        integer_output,
        needs_integer_output: false,
        initialization: Default::default(),
    };
    if body.statements(statements) {
        assert!(
            return_type.is_none(),
            "a value-returning function must not fall through"
        );
        body.end_block(Terminator::Return(None));
    }
    let function = Function {
        track_caller: false,
        locals: body.locals,
        ref_parameters: ref_parameters.to_vec(),
        borrowed_parameters: vec![],
        return_type,
        blocks: body
            .blocks
            .into_iter()
            .map(|block| block.expect("LIR block must be terminated"))
            .collect(),
    };
    body.initialization.validate(&function.blocks)?;
    Ok((function, body.needs_integer_output))
}

struct FunctionLowering<'a> {
    storage: &'a Storage<'a>,
    initialization: initialization::Initialization,
    interactive: bool,
    named_locals: usize,
    nested_places: Vec<(hir::LocalId, super::SequencePath)>,
    locals: Vec<Type>,
    blocks: Vec<Option<BasicBlock>>,
    active_block: BlockId,
    loops: Vec<LoopTargets>,
    operations: Vec<Operation>,
    integer_output: FunctionId,
    needs_integer_output: bool,
}

impl FunctionLowering<'_> {
    fn local(&mut self, ty: Type) -> LocalId {
        let local = LocalId(self.locals.len());
        self.locals.push(ty);
        local
    }

    fn new_block(&mut self) -> BlockId {
        let id = BlockId(self.blocks.len());
        self.blocks.push(None);
        id
    }

    fn start_block(&mut self, block: BlockId) {
        assert!(self.blocks[self.active_block.0].is_some());
        assert!(self.blocks[block.0].is_none());
        self.active_block = block;
    }

    fn end_block(&mut self, terminator: Terminator) {
        let block = &mut self.blocks[self.active_block.0];
        assert!(block.is_none());
        *block = Some(BasicBlock {
            operations: std::mem::take(&mut self.operations),
            terminator,
        });
    }

    fn branch(&mut self, condition: Operand, if_true: BlockId, if_false: BlockId) {
        self.end_block(Terminator::Branch {
            condition,
            if_true,
            if_false,
        });
    }

    fn fail_if(&mut self, condition: Operand, error: RuntimeError) {
        let failure = self.new_block();
        let success = self.new_block();
        self.branch(condition, failure, success);
        self.start_block(failure);
        self.end_block(Terminator::Fail(error));
        self.start_block(success);
    }
}
