# 文法一覧（EBNF）

Rusk 0.3.1 開発版の構文解析で使う規則を、開始記号 `Rusk` から掲載します。構文木のフィールド名を除き、`rusk.par` の全生成規則と字句の先読み条件を残しています。規則名をページ内検索すると、その記号の定義と使われ方をたどれます。

## 記号の読み方

| 記法 | 意味 |
|---|---|
| `A = B C ;` | A は B、C の順で構成される |
| `'let'` | 引用符の中の文字をそのまま書く |
| `A \| B` | A または B のどちらか |
| `[ A ]` | A を省略できる |
| `{ A }` | A を 0 回以上繰り返す |
| `/…/` | 一つの字句を表す正規表現 |
| `?= /…/`、`?! /…/` | 直後が正規表現に一致する場合、一致しない場合に限って直前の字句を採用する。先読みした文字は消費しない |

たとえば `Declaration` の `[ Annotation ]` と `[ Initializer ]` は別々に省略できます。ただし `let x;` は型が決まらず、構文解析後の検査で拒否されます。文法が受け付ける形でも、型や初期化、代入先の条件を満たす必要があります。

## 字句と区切り

空白や改行で字句を区切れます。文字列と文字リテラルの外では `//` から行末までがコメントです。セミコロンを改行で代用できません。識別子は ASCII の英字または `_` で始め、2文字目以降には数字も使えます。

- ファイルには少なくとも一つの項目が必要です。起点のファイルで対話入出力を選ぶときは、最初の項目より前の独立した行に `#interactive` と一度だけ書きます。`#` と名前の間に空白を置けません。
- `Vec<Vec<Int>>` の末尾は型を閉じる `>` が二つです。式の `a >> b` は右シフトです。`JointRight` は、次の文字が `>` または `=` のときだけ先頭の `>` を読みます。
- `x.value` と `x.value()` のドット、`T::<Int>` と `T::Variant` の二重コロンは、後続の字句を見て区別します。
- `let (x, y,) = (1, 2,);` は有効です。`f(x, y,)`、`[x, y,]`、`(Int, Int,)` は末尾カンマを受け付けません。

<!-- generated from rusk.par -->

## ファイルと宣言

まず Rusk から Item、Statement の順にたどります。型名の中には型引数やコンパイル時の値も書けます。

```ebnf
Rusk = Directives Item { Item } ;
Directives = { Directive } ;
Directive = '#' Identifier ;
Item = Include | Statement | TraitDeclaration | Implementation | DerivedType ;
Include = IncludeKeyword StringLiteral ';' ;
DerivedType = DeriveAttribute { DeriveAttribute } ( StructDeclaration | EnumDeclaration ) ;
DeriveAttribute = '#[' Identifier '(' Identifier { ListComma Identifier } ')' ']' ;
TraitDeclaration = TraitKeyword Identifier [ TypeParameters ] [ TypeColon Bounds ] [ WhereClause ] PlainBrace { AssociatedItem } '}' ;
Implementation = ImplKeyword [ TypeParameters ] TypeName [ ForKeyword TypeName ] [ WhereClause ] PlainBrace { AssociatedItem } '}' ;
AssociatedItem = AssociatedType | AssociatedConstant | AssociatedFunction ;
AssociatedType = TypeKeyword Identifier [ TypeColon Bounds ] [ '=' TypeName ] ';' ;
AssociatedConstant = ConstKeyword Identifier TypeColon TypeName [ '=' Expression ] ';' ;
AssociatedFunction = FnKeyword Identifier [ TypeParameters ] '(' [ MethodParameters ] ')' [ FunctionResult ] [ WhereClause ] MethodBody ;
MethodParameters = MethodFirst [ ListComma FunctionParameters ] ;
MethodFirst = Star | MethodBinding ;
MethodBinding = [ RefKeyword ] Identifier [ TypeColon TypeName [ ParameterDefault ] ] ;
MethodBody = Block | ';' ;
WhereClause = WhereKeyword Predicate { ListComma Predicate } [ ListComma ] ;
Predicate = TypeName TypeColon Bounds ;
Bounds = TraitBound { '+' TraitBound } ;
TraitBound = Identifier [ TypeOpen BoundArgument { ListComma BoundArgument } TypeClose ] ;
BoundArgument = TypeName [ '=' TypeName ] ;
FunctionDeclaration = FnKeyword Identifier [ TypeParameters ] '(' [ FunctionParameters ] ')' [ FunctionResult ] [ WhereClause ] Block ;
TypeParameters = '<' GenericParameter { ',' GenericParameter } RightAngle ;
GenericParameter = Identifier [ TypeColon Bounds ] ;
TypeArguments = TypeScope TypeOpen TypeName { ListComma TypeName } TypeClose ;
TypeScope = '::' ?= /(?:\s|\/\/[^\r\n]*[\r\n])*</ ;
VariantScope = /[:][:]/ ?= /(?:\s|\/\/[^\r\n]*[\r\n])*[A-Za-z_]/ ;
VariantConstructor = VariantScope Identifier ;
ListComma = ',' ;
FunctionResult = TypeArrow TypeName ;
FunctionParameters = ParameterSlot { ListComma ParameterSlot } ;
ParameterSlot = Star | ParameterValue ;
Star = '*' ;
ParameterValue = TypedBinding [ ParameterDefault ] ;
ParameterDefault = '=' Expression ;
Bindings = TypedBinding { ',' TypedBinding } ;
TypedBinding = [ RefKeyword ] Identifier TypeColon TypeName ;
TypeColon = ':' ;
TypeArrow = '->' ;
TypeName = NamedType | TupleType | StaticArrayType | NumberLiteral | NegativePattern | TrueLiteral | FalseLiteral ;
NamedType = Identifier [ TypeOpen TypeList TypeClose ] { VariantScope Identifier } ;
TypeList = TypeName { ListComma TypeName } ;
TupleType = '(' TypeName ListComma TypeList ')' ;
StaticArrayType = '[' TypeName ';' TypeName ']' ;
TypeOpen = '<' ;
TypeClose = RightAngle | JointRight ;
RightAngle = '>' ?! /[>=]/ ;
JointRight = '>' ?= /[>=]/ ;
```

## 文と型定義

CommonStatement は値を返せるブロックの中にも書ける文です。構造体のフィールドはセミコロン、列挙子はカンマで区切ります。

```ebnf
Statement = CommonStatement | TupleAssignment | PlaceStatement | IfStatement | MatchStatement | BlockStatement ;
BlockStatement = Block [ ';' ] ;
CommonStatement = FunctionDeclaration | StructDeclaration | EnumDeclaration | TypeAlias | Declaration | Input | ReadInto | Output | ReturnStatement | Iteration | BreakStatement | ContinueStatement ;
StructDeclaration = StructKeyword Identifier [ TypeParameters ] StructOpen { StructField } '}' ;
PlainBrace = '{' ?! /(?:\s|\/\/[^\r\n]*[\r\n])*[A-Za-z_][A-Za-z0-9_]*(?:\s|\/\/[^\r\n]*[\r\n])*:[^:]/ ;
StructOpen = PlainBrace | RecordBrace ;
RecordBrace = '{' ?= /(?:\s|\/\/[^\r\n]*[\r\n])*[A-Za-z_][A-Za-z0-9_]*(?:\s|\/\/[^\r\n]*[\r\n])*:[^:]/ ;
StructField = Identifier TypeColon TypeName ';' ;
EnumDeclaration = EnumKeyword Identifier [ TypeParameters ] PlainBrace [ EnumVariants ] '}' ;
EnumVariants = EnumVariant { ListComma EnumVariant } [ ListComma ] ;
EnumVariant = Identifier [ '(' [ TypeList ] ')' ] ;
TypeAlias = TypeKeyword Identifier '=' TypeName ';' ;
```

## 変数、代入、入出力

代入先には変数名から始まる添字やフィールドを指定できます。分解代入の左辺は二つ以上の代入先をまとめたタプルです。

```ebnf
Declaration = LetKeyword Pattern [ Annotation ] [ Initializer ] ';' ;
Initializer = '=' Expression DeclarationEnd ;
DeclarationEnd = [ ElseKeyword Block ] ;
Annotation = TypeColon TypeName ;
TupleAssignment = TuplePlaces '=' Expression ';' ;
TuplePlaces = '(' AssignmentPlace ListComma AssignmentPlace { ListComma AssignmentPlace } [ ListComma ] ')' ;
AssignmentPlace = NamedPlace | TuplePlaces ;
NamedPlace = Identifier { PlaceStep } ;
PlaceStatement = Identifier { PlaceStep } PlaceAction ';' ;
PlaceAction = AssignValue | CallChain ;
CallChain = CallStart { PostfixPart } ;
CallStart = NamedCall | MethodCall ;
NamedCall = [ TypeArguments ] [ VariantConstructor ] CallBody ;
AssignValue = AssignmentOperator Expression ;
PlaceStep = Index | Field ;
Field = FieldDot Identifier ;
FieldDot = '.' ?! /(?:\s|\/\/[^\r\n]*[\r\n])*[A-Za-z_][A-Za-z0-9_]*(?:\s|\/\/[^\r\n]*[\r\n])*(?:\(|::)/ ;
AssignmentOperator = '=' | CompoundOperator | RightShiftAssign ;
RightShiftAssign = JointRight JointRight '=' ;
CompoundOperator = /(?:<<|\*\*|<\?|>\?|[+\-*\/%&|^])=/ ;
Input = InputKeyword InputBindings ';' ;
InputBindings = InputBinding { ',' InputBinding } ;
InputBinding = InputTarget { ',' InputTarget } TypeColon TypeName ;
ReadInto = ReadKeyword InputTarget { ',' InputTarget } ';' ;
InputTarget = Identifier [ InputLength ] ;
InputLength = '(' CallItems ')' ;
Output = OutputKeyword [ Arguments ] ';' ;
ReturnStatement = ReturnKeyword [ Expression ] ';' ;
```

## 条件とパターン

Pattern の縦棒は候補の区切りです。式中の BitOr とは異なり、左右の整数を計算しません。

```ebnf
Condition = PatternCondition | Expression ;
PatternCondition = LetPattern '=' Expression PatternGuard ;
LetPattern = LetKeyword Pattern ;
Pattern = PatternAtom { '|' PatternAtom } ;
PatternAtom = NamedPattern | Literal | NegativePattern | GroupedPattern ;
GroupedPattern = '(' [ Pattern [ PatternTail [ ListComma ] ] ] ')' ;
PatternTail = ListComma Pattern { ListComma Pattern } ;
NamedPattern = Identifier [ PatternSuffix ] ;
PatternSuffix = PayloadPattern | TypedPattern ;
TypedPattern = [ TypeArguments ] PatternBody ;
PatternBody = VariantPattern | RecordPattern ;
VariantPattern = VariantScope Identifier [ PayloadPattern ] ;
RecordPattern = StructOpen [ RecordPatternFields ] '}' ;
RecordPatternFields = RecordPatternField { ListComma RecordPatternField } [ ListComma ] ;
RecordPatternField = RangeDots | FieldPattern ;
FieldPattern = Identifier [ TypeColon Pattern ] ;
PayloadPattern = '(' [ Pattern [ PatternTail ] [ ListComma ] ] ')' ;
NegativePattern = '-' NumberLiteral ;
PatternGuard = [ IfKeyword Expression ] ;
IfStatement = IfKeyword Condition Block [ ElseClause ] ;
ElseClause = ElseKeyword ElseBranch ;
ElseBranch = Block | IfStatement ;
```

## ループとブロック

LoopLabel はループの前に付けます。do の末尾はセミコロンか else ブロックのどちらかです。

```ebnf
Iteration = [ LoopLabel ] LoopForm ;
LoopLabel = LoopLabelName TypeColon ;
LoopForm = DoStatement | WhileStatement | LoopStatement | RepStatement | ForStatement ;
DoStatement = DoKeyword Block WhileKeyword Expression DoEnd ;
DoEnd = LoopElse | ';' ;
WhileStatement = WhileKeyword Condition Block [ LoopElse ] ;
LoopStatement = LoopKeyword Block ;
ForStatement = ForKeyword ForHead Block [ LoopElse ] ;
ForHead = NamedFor | PatternFor | TupleFor ;
TupleFor = '(' Pattern PatternTail ')' InputKeyword ForSource ;
NamedFor = Identifier InputKeyword ForSource ;
PatternFor = LetPattern InputKeyword ForSource PatternGuard ;
RepStatement = RepHead Block [ LoopElse ] ;
RepHead = ForwardRep | ReverseRep ;
ForwardRep = RepKeyword RepBounds ;
ReverseRep = RrepKeyword IndexedRep ;
RepBounds = IndexedRep | Expression ;
IndexedRep = Identifier ',' Expression [ RepEnd ] ;
RepEnd = ',' Expression [ RepStep ] ;
RepStep = ',' Expression ;
ForSource = Expression ;
LoopElse = ElseKeyword Block ;
BreakStatement = BreakKeyword [ Identifier ] ';' ;
ContinueStatement = ContinueKeyword [ Identifier ] ';' ;
Block = BlockHead { Statement } '}' ;
BlockHead = PlainBrace | LabelledBlockHead ;
LabelledBlockHead = RecordBrace LoopLabel LoopForm ;
```

## 式と演算子

優先順位の低い側から並んでいます。右側で同じ規則を呼ぶ形と、同じ段階を繰り返す形の違いは [演算子一覧](operators.md) で確認できます。

```ebnf
Expression = Lambda | LogicalExpression [ ExpressionTail ] ;
ExpressionTail = Coalescing | AssignmentTail ;
AssignmentTail = AssignmentOperator Expression ;
Lambda = '(' [ Bindings ] ')' ArmArrow Expression ;
LogicalExpression = OrExpression [ RangeEnd ] ;
RangeEnd = RangeOperator OrExpression ;
RangeOperator = RangeDots | InclusiveDots ;
InclusiveDots = '..=' ;
RangeDots = '..' ?! /(?:\s|\/\/[^\r\n]*[\r\n])*\]/ ;
SliceEnd = '..' ?= /(?:\s|\/\/[^\r\n]*[\r\n])*\]/ ;
OrExpression = LogicalAnd { Disjunction } ;
Coalescing = CoalesceOperator Expression ;
CoalesceOperator = '??' ;
Disjunction = '||' LogicalAnd ;
LogicalAnd = BitOr { Conjunction } ;
Conjunction = '&&' BitOr ;
BitOr = BitXor { BitOrTail } ;
BitOrTail = '|' BitXor ;
BitXor = BitAnd { BitXorTail } ;
BitXorTail = '^' BitAnd ;
BitAnd = Compared { BitAndTail } ;
BitAndTail = '&' Compared ;
Compared = ThreeWay { Comparison } ;
Comparison = Equal | NotEqual | Less | LessEqual | Greater | GreaterEqual ;
Equal = '==' ThreeWay ;
NotEqual = '!=' ThreeWay ;
Less = '<' ThreeWay ;
LessEqual = '<=' ThreeWay ;
Greater = RightAngle ThreeWay ;
GreaterEqual = JointRight '=' ThreeWay ;
ThreeWay = Extremum [ ThreeWayTail ] ;
ThreeWayTail = Spaceship Extremum ;
Spaceship = '<=>' ;
Extremum = Shift { ExtremumOperator } ;
ExtremumOperator = Minimum | Maximum ;
Minimum = '<?' Shift ;
Maximum = '>?' Shift ;
Shift = Sum { ShiftOperator } ;
ShiftOperator = ShiftLeft | ShiftRight ;
ShiftLeft = '<<' Sum ;
ShiftRight = JointRight RightAngle Sum ;
Sum = Product { Additive } ;
Additive = Add | Subtract ;
Add = '+' Product ;
Subtract = '-' Product ;
Product = Unary { Multiplicative } ;
Multiplicative = Multiply | Divide | Remainder ;
Multiply = '*' Unary ;
Divide = '/' Unary ;
Remainder = '%' Unary ;
Unary = Negation | UnaryPlus | BitNot | LogicalNot | Power ;
Power = Postfix [ Exponent ] ;
Exponent = '**' Unary ;
Postfix = Primary { PostfixPart } ;
PostfixPart = Index | MethodCall | Field | Unwrap | CallBody ;
Unwrap = '?!' ;
MethodCall = MethodDot Identifier CallArguments ;
MethodDot = '.' ?= /(?:\s|\/\/[^\r\n]*[\r\n])*[A-Za-z_][A-Za-z0-9_]*(?:\s|\/\/[^\r\n]*[\r\n])*(?:\(|::)/ ;
Index = '[' IndexBody ']' ;
IndexBody = Expression [ SliceEnd ] | PrefixRange ;
PrefixRange = RangeEnd | SliceEnd ;
LogicalNot = '!' Unary ;
Negation = '-' Unary ;
UnaryPlus = '+' Unary ;
BitNot = '~' Unary ;
Literal = NumberLiteral | CharLiteral | StringLiteral | TrueLiteral | FalseLiteral ;
```

## 基本式、分岐、呼び出し

値を返す match の各枝は、ブロックで終わる場合を除いて末尾にカンマが必要です。通常の呼び出しの引数リストには末尾カンマを付けません。

```ebnf
Primary = Literal | NamedValue | Parenthesized | IfExpression | MatchExpression | VectorLiteral | ValueBlock ;
MatchStatement = MatchKeyword Expression PlainBrace { StatementArm } '}' [ ';' ] ;
StatementArm = ArmHead ArmArrow Block [ ',' ] ;
MatchExpression = MatchKeyword Expression PlainBrace { ValueArm } '}' ;
ValueArm = ArmHead ArmValue ;
ArmHead = Pattern PatternGuard ;
ArmValue = BlockArrow ValueBlock [ ',' ] | ExprArrow Expression ',' ;
ArmArrow = BlockArrow | ExprArrow ;
BlockArrow = '=>' ?= /(?:\s|\/\/[^\r\n]*[\r\n])*\{/ ;
ExprArrow = '=>' ?! /(?:\s|\/\/[^\r\n]*[\r\n])*\{/ ;
VectorLiteral = '[' [ VectorElements ] ']' ;
VectorElements = Expression [ VectorTail ] ;
VectorTail = RepeatElements | MoreElements ;
RepeatElements = ';' Expression ;
MoreElements = ',' Expression { ',' Expression } ;
Parenthesized = '(' Expression [ ListComma Arguments [ ListComma ] ] ')' ;
IfExpression = IfKeyword Condition ValueBlock ElseKeyword ElseValue ;
ValueBlock = BlockHead ValueItems '}' ;
ValueItems = { CommonStatement } [ Expression [ DiscardedValue ] ] ;
DiscardedValue = ';' ValueItems ;
ElseValue = ValueBlock | IfExpression ;
RecordValue = RecordBrace RecordEntry { ',' RecordEntry } [ ',' ] '}' ;
RecordEntry = Identifier TypeColon Expression ;
NamedValue = Identifier [ NamedTail ] ;
NamedTail = TypeArguments [ ValueBody ] | ValueBody ;
ValueBody = RecordValue | VariantConstructor ;
CallArguments = [ TypeArguments ] CallBody ;
CallBody = '(' [ CallItems ] ')' ;
CallItems = CallItem { ListComma CallItem } ;
CallItem = [ ArgumentLabel ] Expression [ InferredBody ] ;
InferredBody = ArmArrow Expression ;
ArgumentLabel = Identifier TypeColon ;
Arguments = Expression { ',' Expression } ;
TraitKeyword = 'trait' ?= /[^A-Za-z0-9_]/ ;
ImplKeyword = 'impl' ?= /[^A-Za-z0-9_]/ ;
WhereKeyword = 'where' ?= /[^A-Za-z0-9_]/ ;
ConstKeyword = 'const' ?= /[^A-Za-z0-9_]/ ;
```

## キーワードとリテラル

キーワードの直後に英数字またはアンダースコアが続くときは、識別子の途中で区切りません。数値の符号は単項演算子や負数パターンとして別に扱います。

```ebnf
StructKeyword = 'struct' ?= /[^A-Za-z0-9_]/ ;
EnumKeyword = 'enum' ?= /[^A-Za-z0-9_]/ ;
TypeKeyword = 'type' ?= /[^A-Za-z0-9_]/ ;
RefKeyword = 'ref' ?= /[^A-Za-z0-9_]/ ;
IncludeKeyword = 'include' ?= /[^A-Za-z0-9_]/ ;
FnKeyword = 'fn' ?= /[^A-Za-z0-9_]/ ;
LetKeyword = 'let' ?= /[^A-Za-z0-9_]/ ;
ReadKeyword = 'rd' ?= /[^A-Za-z0-9_]/ ;
InputKeyword = 'in' ?= /[^A-Za-z0-9_]/ ;
OutputKeyword = /w[trf]/ ?= /[^A-Za-z0-9_]/ ;
ReturnKeyword = 'return' ?= /[^A-Za-z0-9_]/ ;
MatchKeyword = 'match' ?= /[^A-Za-z0-9_]/ ;
IfKeyword = 'if' ?= /[^A-Za-z0-9_]/ ;
ElseKeyword = 'else' ?= /[^A-Za-z0-9_]/ ;
DoKeyword = 'do' ?= /[^A-Za-z0-9_]/ ;
WhileKeyword = 'while' ?= /[^A-Za-z0-9_]/ ;
LoopKeyword = 'loop' ?= /[^A-Za-z0-9_]/ ;
RepKeyword = 'rep' ?= /[^A-Za-z0-9_]/ ;
RrepKeyword = 'rrep' ?= /[^A-Za-z0-9_]/ ;
ForKeyword = 'for' ?= /[^A-Za-z0-9_]/ ;
BreakKeyword = 'break' ?= /[^A-Za-z0-9_]/ ;
ContinueKeyword = 'continue' ?= /[^A-Za-z0-9_]/ ;
TrueLiteral = 'true' ?= /[^A-Za-z0-9_]/ ;
FalseLiteral = 'false' ?= /[^A-Za-z0-9_]/ ;
NumberLiteral = /(?:[0-9]+\.[0-9]+(?:[eE][+-]?[0-9]+)?|[0-9]+[eE][+-]?[0-9]+|[0-9]+(?:i128)?)/ ;
CharLiteral = /'(\\.|[^'\\\r\n])'/ ;
StringLiteral = /"(\\.|[^"\\\r\n])*"/ ;
LoopLabelName = /[_A-Za-z][_A-Za-z0-9]*/ ?= /(?:\s|\/\/[^\r\n]*[\r\n])*:(?:\s|\/\/[^\r\n]*[\r\n])*(?:while|do|for|rep|rrep|loop)[^A-Za-z0-9_]/ ;
Identifier = /[A-Za-z_][A-Za-z0-9_]*/ ;
```
