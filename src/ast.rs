#![allow(dead_code)]
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Visibility {
    Public,
    Private,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TypeDecl {
    Int,
    Float,
    String,
    Bool,
    Void,
    Custom(String),
    Array(Box<TypeDecl>),
    Dict(Box<TypeDecl>, Box<TypeDecl>),
}

#[derive(Clone, Debug)]
pub struct StructDecl {
    pub name: String,
    pub fields: HashMap<String, TypeDecl>,
}

#[derive(Clone, Debug)]
pub struct FieldDecl {
    pub is_const: bool,
    pub name: String,
    pub type_decl: TypeDecl,
    pub init_expr: Option<Expression>,
}

#[derive(Clone, Debug)]
pub struct MethodDecl {
    pub visibility: Visibility,
    pub name: String,
    pub ret_type: TypeDecl,
    pub args: Vec<(TypeDecl, String)>,
    pub statements: Vec<Statement>,
}

#[derive(Clone, Debug)]
pub struct DependencyDecl {
    pub name: String,
    pub requires: Vec<String>,
    pub require_parents: Vec<String>,
    pub require_children: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ClassDecl {
    pub name: String,
    pub fields: HashMap<String, FieldDecl>,
    pub methods: HashMap<String, MethodDecl>,
}

#[derive(Clone, Debug)]
pub struct StateBindingDecl {
    pub event_name: String,
    pub args: Vec<(TypeDecl, String)>,
    // 📌 修正: 単一の Expression ではなく、Statement のリストを保持するように変更
    pub statements: Vec<Statement>,
}

#[derive(Clone, Debug)]
pub struct StateItemDecl {
    pub name: String,
    pub label: Option<String>,
    pub visibility: Visibility,
    pub is_default: bool,
    pub allowed_transitions: Option<Vec<String>>,
    pub bindings: HashMap<String, StateBindingDecl>,
    pub assignments: Vec<(String, Expression)>,
}

#[derive(Clone, Debug)]
pub struct StateDecl {
    pub name: String,
    pub items: HashMap<String, StateItemDecl>,
}

#[derive(Clone, Debug)]
pub struct SystemBlueprint {
    pub module_name: String,
    pub structs: HashMap<String, StructDecl>,
    pub dependencies: HashMap<String, DependencyDecl>,
    pub classes: HashMap<String, ClassDecl>,
    pub states: HashMap<String, StateDecl>,
    pub global_functions: HashMap<String, MethodDecl>,
}

impl SystemBlueprint {
    pub fn new() -> Self {
        SystemBlueprint {
            module_name: "global".into(),
            structs: HashMap::new(),
            dependencies: HashMap::new(),
            classes: HashMap::new(),
            states: HashMap::new(),
            global_functions: HashMap::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Expression {
    LiteralInt(i32),
    LiteralFloat(f32),
    LiteralString(String),
    LiteralBool(bool),
    LiteralNull,
    ArrayLiteral(Vec<Expression>),
    DictLiteral(Vec<(Expression, Expression)>),
    NewArray(TypeDecl, Box<Expression>),
    Identifier(String),
    PropertyAccess(Box<Expression>, String),
    IndexAccess(Box<Expression>, Box<Expression>),
    MethodCall(Box<Expression>, String, Vec<Expression>),
    BinaryOp(Box<Expression>, String, Box<Expression>),
    Cast(Box<Expression>, TypeDecl), // 📌 as による型キャスト
}

#[derive(Clone, Debug)]
pub enum Statement {
    Assignment(Expression, Expression),
    ExpressionStmt(Expression),
    If(Expression, Vec<Statement>, Vec<Statement>),
    Switch(Expression, Vec<(Expression, Vec<Statement>)>), // 📌 switch構文
    While(Expression, Vec<Statement>),
    For(Box<Statement>, Expression, Box<Statement>, Vec<Statement>),
    Return(Expression),
    ReturnVoid,
    Throw(Expression),
    TryCatch(Vec<Statement>, String, Vec<Statement>),
}