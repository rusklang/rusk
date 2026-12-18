use super::*;

pub(super) fn emit_records(output: &mut String, program: &Program) {
    if !program.records.is_empty() {
        output.push_str(include_str!("records.hpp"));
        for id in program.records.keys() {
            writeln!(output, "struct Record{id};").unwrap();
        }
        let inline = crate::codegen::layout::InlineRecords::new(program);
        for (id, layout) in &program.records {
            if layout.immutable && !inline.contains(*id) {
                writeln!(output, "template<> struct record_box<Record{id}> : immutable_record_box<Record{id}> {{ using immutable_record_box<Record{id}>::immutable_record_box; }};").unwrap();
            }
        }
        for id in inline
            .order
            .iter()
            .chain(program.records.keys().filter(|id| !inline.contains(**id)))
        {
            let fields = &program.records[id].fields;
            writeln!(output, "struct Record{id} {{").unwrap();
            for (index, &ty) in fields.iter().enumerate() {
                writeln!(output, "    {} f{index}{{}};", type_name(ty)).unwrap();
            }
            writeln!(
                output,
                "    bool operator==(const Record{id}&) const = default;\n}};"
            )
            .unwrap();
            if inline.contains(*id) {
                writeln!(output, "template<> struct record_box<Record{id}> : inline_record<Record{id}> {{ using inline_record<Record{id}>::inline_record; }};").unwrap();
            }
        }
    }
}
pub(super) fn type_name(ty: Type) -> String {
    match ty {
        Type::Record(id) => format!("record_box<Record{id}>"),
        Type::Int => "i64".into(),
        Type::Int128 => "i128".into(),
        Type::Float => "double".into(),
        Type::Char => "byte".into(),
        Type::Bool => "bool".into(),
        Type::Str => "str".into(),
        Type::Vector { .. } => {
            let element = ty.sequence_element().unwrap();
            let name = if element == Type::Bool {
                "byte".into()
            } else {
                type_name(element)
            };
            format!("std::vector<{name}>")
        }
    }
}
