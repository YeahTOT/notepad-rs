//! Full 65+ language catalog matching every letter group in Notepad--'s
//! Language menu, plus user-defined languages and custom extension bindings.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Base syntax family for user-defined languages (matches Notepad--'s `UserLangMother`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UserLangMother {
    #[default]
    None,
    Cpp,
}

/// User-defined language specification (matches Notepad--'s `LangStyleDefine`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserDefinedLanguage {
    pub name: String,
    pub mother: UserLangMother,
    pub extensions: Vec<String>,
    pub keywords: Vec<String>,
    pub line_comment: String,
    pub block_comment_open: String,
    pub block_comment_close: String,
}

/// Static specification of a language in the catalog.
#[derive(Debug, Clone)]
pub struct LanguageSpec {
    pub id: String,
    pub display_name: String,
    pub menu_group: char,
    pub extensions: Vec<String>,
    pub line_comment: String,
    pub block_comment_open: String,
    pub block_comment_close: String,
    pub keywords: Vec<String>,
    pub keyword_set: HashSet<String>,
    pub keyword_set_lower: HashSet<String>,
    pub syntect_token: Option<String>,
}

/// Catalog of built-in languages, custom extension overrides, and user-defined languages.
#[derive(Debug, Clone)]
pub struct LanguageCatalog {
    pub languages: Vec<LanguageSpec>,
    id_index: HashMap<String, usize>,
    pub custom_ext_overrides: HashMap<String, String>,
    pub user_languages: Vec<UserDefinedLanguage>,
}

impl Default for LanguageCatalog {
    fn default() -> Self {
        Self::new()
    }
}

impl LanguageCatalog {
    pub fn new() -> Self {
        let mut langs = Vec::new();
        let mut add = |id: &str,
                       name: &str,
                       group: char,
                       exts: &[&str],
                       lc: &str,
                       bco: &str,
                       bcc: &str,
                       syn: Option<&str>,
                       kws: &[&str]| {
            let keywords: Vec<String> = kws.iter().map(|s| (*s).to_owned()).collect();
            let keyword_set: HashSet<String> = keywords.iter().cloned().collect();
            let keyword_set_lower: HashSet<String> =
                keywords.iter().map(|s| s.to_ascii_lowercase()).collect();
            langs.push(LanguageSpec {
                id: id.into(),
                display_name: name.into(),
                menu_group: group,
                extensions: exts.iter().map(|s| (*s).to_owned()).collect(),
                line_comment: lc.into(),
                block_comment_open: bco.into(),
                block_comment_close: bcc.into(),
                keywords,
                keyword_set,
                keyword_set_lower,
                syntect_token: syn.map(str::to_owned),
            });
        };

        // Top-level common formats
        add(
            "txt",
            "Plain Text (TXT)",
            '*',
            &["txt", "log", "text"],
            "",
            "",
            "",
            None,
            &[],
        );
        add(
            "xml",
            "XML",
            '*',
            &["xml", "xsl", "xslt", "svg", "ui", "csproj", "plist"],
            "",
            "<!--",
            "-->",
            Some("xml"),
            &[],
        );
        add(
            "yaml",
            "YAML",
            '*',
            &["yaml", "yml"],
            "#",
            "",
            "",
            Some("yaml"),
            &["true", "false", "null"],
        );
        add(
            "toml",
            "TOML",
            'T',
            &["toml"],
            "#",
            "",
            "",
            None,
            &["true", "false"],
        );

        // A
        add(
            "asp",
            "ASP",
            'A',
            &["asp", "asa"],
            "'",
            "",
            "",
            Some("asp"),
            &["Dim", "Sub", "End", "If", "Then", "Else", "Function"],
        );
        add(
            "actionscript",
            "ActionScript",
            'A',
            &["as", "mx"],
            "//",
            "/*",
            "*/",
            Some("as"),
            &[
                "package", "class", "function", "var", "const", "import", "public", "private",
                "return",
            ],
        );
        add(
            "assembly",
            "Assembly",
            'A',
            &["asm", "s", "S", "nasm"],
            ";",
            "/*",
            "*/",
            None,
            &[
                "mov", "add", "sub", "mul", "div", "jmp", "je", "jne", "call", "ret", "push",
                "pop", "cmp", "lea", "xor", "section", "global", "extern", "db", "dw", "dd", "dq",
            ],
        );
        add(
            "autoit",
            "AutoIt",
            'A',
            &["au3"],
            ";",
            "#cs",
            "#ce",
            None,
            &[
                "Func", "EndFunc", "Local", "Global", "If", "Then", "Else", "EndIf", "While",
                "WEnd",
            ],
        );
        add(
            "avisynth",
            "AviSynth",
            'A',
            &["avs", "avsi"],
            "#",
            "",
            "",
            None,
            &["function", "return", "global", "try", "catch"],
        );
        add(
            "asn1",
            "ASN.1",
            'A',
            &["asn", "asn1"],
            "--",
            "/*",
            "*/",
            None,
            &[
                "DEFINITIONS",
                "BEGIN",
                "END",
                "SEQUENCE",
                "CHOICE",
                "INTEGER",
                "OCTET",
                "STRING",
                "OBJECT",
                "IDENTIFIER",
            ],
        );

        // B
        add(
            "baanc",
            "BaanC",
            'B',
            &["bc", "cln"],
            "|",
            "",
            "",
            None,
            &[
                "function", "domain", "long", "string", "double", "if", "then", "else", "endif",
            ],
        );
        add(
            "bash",
            "Bash",
            'B',
            &["sh", "bash", "bashrc", "zsh"],
            "#",
            "",
            "",
            Some("sh"),
            &[
                "if", "then", "else", "elif", "fi", "for", "in", "do", "done", "while", "case",
                "esac", "function", "local", "export", "return", "echo",
            ],
        );
        add(
            "batch",
            "Batch",
            'B',
            &["bat", "cmd", "nt"],
            "REM",
            "",
            "",
            Some("bat"),
            &[
                "echo", "set", "if", "else", "for", "in", "do", "goto", "call", "exit", "setlocal",
                "endlocal",
            ],
        );
        add(
            "blitzbasic",
            "BlitzBasic",
            'B',
            &["bb"],
            ";",
            "",
            "",
            None,
            &[
                "Function", "End", "Local", "Global", "If", "Then", "Else", "EndIf", "For", "Next",
            ],
        );

        // C
        add(
            "c",
            "C",
            'C',
            &["c", "h"],
            "//",
            "/*",
            "*/",
            Some("c"),
            &[
                "auto", "break", "case", "char", "const", "continue", "default", "do", "double",
                "else", "enum", "extern", "float", "for", "goto", "if", "inline", "int", "long",
                "register", "return", "short", "signed", "sizeof", "static", "struct", "switch",
                "typedef", "union", "unsigned", "void", "volatile", "while",
            ],
        );
        add(
            "cpp",
            "C++",
            'C',
            &["cpp", "cc", "cxx", "hpp", "hh", "hxx", "ino"],
            "//",
            "/*",
            "*/",
            Some("cpp"),
            &[
                "alignas",
                "auto",
                "bool",
                "break",
                "case",
                "catch",
                "char",
                "class",
                "const",
                "constexpr",
                "continue",
                "default",
                "delete",
                "do",
                "double",
                "else",
                "enum",
                "explicit",
                "export",
                "extern",
                "false",
                "float",
                "for",
                "friend",
                "if",
                "inline",
                "int",
                "long",
                "mutable",
                "namespace",
                "new",
                "noexcept",
                "nullptr",
                "operator",
                "override",
                "private",
                "protected",
                "public",
                "return",
                "short",
                "signed",
                "sizeof",
                "static",
                "struct",
                "switch",
                "template",
                "this",
                "throw",
                "true",
                "try",
                "typedef",
                "typename",
                "union",
                "unsigned",
                "using",
                "virtual",
                "void",
                "volatile",
                "while",
            ],
        );
        add(
            "csharp",
            "C#",
            'C',
            &["cs"],
            "//",
            "/*",
            "*/",
            Some("cs"),
            &[
                "abstract",
                "as",
                "async",
                "await",
                "bool",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "decimal",
                "default",
                "delegate",
                "do",
                "double",
                "else",
                "enum",
                "event",
                "explicit",
                "extern",
                "false",
                "finally",
                "float",
                "for",
                "foreach",
                "if",
                "in",
                "int",
                "interface",
                "internal",
                "is",
                "lock",
                "long",
                "namespace",
                "new",
                "null",
                "object",
                "operator",
                "out",
                "override",
                "params",
                "private",
                "protected",
                "public",
                "readonly",
                "record",
                "ref",
                "return",
                "sealed",
                "short",
                "static",
                "string",
                "struct",
                "switch",
                "this",
                "throw",
                "true",
                "try",
                "typeof",
                "using",
                "var",
                "virtual",
                "void",
                "while",
            ],
        );
        add(
            "objc",
            "Objective-C",
            'C',
            &["m", "mm"],
            "//",
            "/*",
            "*/",
            Some("m"),
            &[
                "@interface",
                "@implementation",
                "@end",
                "@property",
                "@synthesize",
                "@protocol",
                "id",
                "nil",
                "YES",
                "NO",
                "self",
                "super",
            ],
        );
        add(
            "css",
            "CSS",
            'C',
            &["css", "scss", "less"],
            "",
            "/*",
            "*/",
            Some("css"),
            &[
                "display",
                "position",
                "color",
                "background",
                "margin",
                "padding",
                "border",
                "flex",
                "grid",
                "font",
                "width",
                "height",
            ],
        );
        add(
            "cmake",
            "CMake",
            'C',
            &["cmake"],
            "#",
            "#[[",
            "]]",
            None,
            &[
                "cmake_minimum_required",
                "project",
                "add_executable",
                "add_library",
                "target_link_libraries",
                "target_include_directories",
                "find_package",
                "set",
                "if",
                "else",
                "endif",
                "foreach",
                "endforeach",
                "function",
                "endfunction",
                "macro",
                "endmacro",
                "include",
                "option",
                "install",
            ],
        );
        add(
            "coffeescript",
            "CoffeeScript",
            'C',
            &["coffee"],
            "#",
            "###",
            "###",
            None,
            &[
                "if", "then", "else", "unless", "for", "in", "of", "while", "class", "extends",
                "return", "try", "catch", "finally",
            ],
        );
        add(
            "csound",
            "Csound",
            'C',
            &["csd", "orc", "sco"],
            ";",
            "/*",
            "*/",
            None,
            &["instr", "endin", "opcode", "endop", "sr", "ksmps", "nchnls"],
        );

        // D
        add(
            "d",
            "D",
            'D',
            &["d"],
            "//",
            "/*",
            "*/",
            Some("d"),
            &[
                "module",
                "import",
                "class",
                "struct",
                "interface",
                "enum",
                "auto",
                "const",
                "immutable",
                "pure",
                "nothrow",
                "return",
                "if",
                "else",
                "for",
                "foreach",
                "while",
            ],
        );
        add(
            "diff",
            "Diff",
            'D',
            &["diff", "patch"],
            "",
            "",
            "",
            Some("diff"),
            &[],
        );

        // E
        add(
            "escript",
            "ESCRIPT",
            'E',
            &["em", "src"],
            "//",
            "/*",
            "*/",
            None,
            &[
                "program",
                "endprogram",
                "function",
                "endfunction",
                "var",
                "const",
                "if",
                "else",
                "endif",
            ],
        );
        add(
            "erlang",
            "Erlang",
            'E',
            &["erl", "hrl"],
            "%",
            "",
            "",
            Some("erl"),
            &[
                "after", "and", "band", "begin", "bnot", "bor", "case", "catch", "div", "end",
                "fun", "if", "let", "not", "of", "or", "receive", "rem", "try", "when",
            ],
        );
        add(
            "edifact",
            "Edifact",
            'E',
            &["edi"],
            "",
            "",
            "",
            None,
            &["UNB", "UNH", "UNT", "UNZ", "BGM", "DTM", "NAD", "LIN"],
        );

        // F
        add(
            "fortran",
            "Fortran",
            'F',
            &["f90", "f95", "f03", "f08"],
            "!",
            "",
            "",
            None,
            &[
                "program",
                "end",
                "subroutine",
                "function",
                "module",
                "use",
                "implicit",
                "none",
                "integer",
                "real",
                "character",
                "logical",
                "if",
                "then",
                "else",
                "endif",
                "do",
                "enddo",
            ],
        );
        add(
            "fortran77",
            "Fortran77",
            'F',
            &["f", "for", "f77"],
            "C",
            "",
            "",
            None,
            &[
                "PROGRAM",
                "SUBROUTINE",
                "FUNCTION",
                "INTEGER",
                "REAL",
                "DOUBLE",
                "PRECISION",
                "IF",
                "THEN",
                "ELSE",
                "ENDIF",
                "DO",
                "CONTINUE",
                "RETURN",
                "END",
            ],
        );
        add(
            "forth",
            "Forth",
            'F',
            &["fs", "fth", "4th"],
            "\\",
            "(",
            ")",
            None,
            &[
                "IF", "ELSE", "THEN", "BEGIN", "UNTIL", "DO", "LOOP", "VARIABLE", "CONSTANT",
            ],
        );
        add(
            "freebasic",
            "FreeBasic",
            'F',
            &["bas", "bi"],
            "'",
            "/'",
            "'/",
            None,
            &[
                "Dim", "As", "Sub", "Function", "End", "If", "Then", "Else", "For", "Next",
                "While", "Wend", "Return",
            ],
        );

        // G
        add(
            "go",
            "Go",
            'G',
            &["go"],
            "//",
            "/*",
            "*/",
            Some("go"),
            &[
                "break",
                "case",
                "chan",
                "const",
                "continue",
                "default",
                "defer",
                "else",
                "fallthrough",
                "for",
                "func",
                "go",
                "goto",
                "if",
                "import",
                "interface",
                "map",
                "package",
                "range",
                "return",
                "select",
                "struct",
                "switch",
                "type",
                "var",
            ],
        );

        // H
        add(
            "html",
            "HTML",
            'H',
            &["html", "htm", "xhtml", "shtml"],
            "",
            "<!--",
            "-->",
            Some("html"),
            &[],
        );

        // I
        add(
            "idl",
            "IDL",
            'I',
            &["idl", "odl"],
            "//",
            "/*",
            "*/",
            None,
            &[
                "interface",
                "module",
                "struct",
                "enum",
                "typedef",
                "in",
                "out",
                "inout",
                "void",
                "long",
                "string",
                "sequence",
            ],
        );
        add(
            "ini",
            "INI",
            'I',
            &["ini", "cfg", "conf", "inf"],
            ";",
            "",
            "",
            None,
            &["true", "false", "yes", "no"],
        );
        add(
            "intelhex",
            "Intel HEX",
            'I',
            &["hex", "ihex"],
            "",
            "",
            "",
            None,
            &[],
        );

        // J
        add(
            "java",
            "Java",
            'J',
            &["java"],
            "//",
            "/*",
            "*/",
            Some("java"),
            &[
                "abstract",
                "assert",
                "boolean",
                "break",
                "byte",
                "case",
                "catch",
                "char",
                "class",
                "continue",
                "default",
                "do",
                "double",
                "else",
                "enum",
                "extends",
                "final",
                "finally",
                "float",
                "for",
                "if",
                "implements",
                "import",
                "instanceof",
                "int",
                "interface",
                "long",
                "new",
                "package",
                "private",
                "protected",
                "public",
                "return",
                "short",
                "static",
                "super",
                "switch",
                "synchronized",
                "this",
                "throw",
                "throws",
                "try",
                "void",
                "volatile",
                "while",
            ],
        );
        add(
            "javascript",
            "JavaScript",
            'J',
            &["js", "mjs", "cjs", "jsx"],
            "//",
            "/*",
            "*/",
            Some("js"),
            &[
                "async",
                "await",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "debugger",
                "default",
                "delete",
                "do",
                "else",
                "export",
                "extends",
                "false",
                "finally",
                "for",
                "function",
                "if",
                "import",
                "in",
                "instanceof",
                "let",
                "new",
                "null",
                "of",
                "return",
                "static",
                "super",
                "switch",
                "this",
                "throw",
                "true",
                "try",
                "typeof",
                "undefined",
                "var",
                "void",
                "while",
                "yield",
            ],
        );
        add(
            "jsp",
            "JSP",
            'J',
            &["jsp", "jspx"],
            "//",
            "<%--",
            "--%>",
            Some("html"),
            &["page", "include", "taglib"],
        );
        add(
            "json",
            "JSON",
            'J',
            &["json", "jsonc"],
            "",
            "",
            "",
            Some("json"),
            &["true", "false", "null"],
        );

        // L
        add(
            "lua",
            "Lua",
            'L',
            &["lua"],
            "--",
            "--[[",
            "]]",
            Some("lua"),
            &[
                "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto",
                "if", "in", "local", "nil", "not", "or", "repeat", "return", "then", "true",
                "until", "while",
            ],
        );
        add(
            "lisp",
            "Lisp",
            'L',
            &["lisp", "lsp", "cl", "el"],
            ";",
            "#|",
            "|#",
            Some("lisp"),
            &[
                "defun",
                "defvar",
                "defparameter",
                "let",
                "lambda",
                "if",
                "cond",
                "progn",
                "setq",
                "quote",
                "car",
                "cdr",
                "cons",
                "list",
            ],
        );
        add(
            "latex",
            "LaTeX",
            'L',
            &["tex", "sty", "cls", "bib"],
            "%",
            "",
            "",
            Some("tex"),
            &[
                "\\documentclass",
                "\\usepackage",
                "\\begin",
                "\\end",
                "\\section",
                "\\subsection",
                "\\chapter",
                "\\label",
                "\\ref",
                "\\cite",
            ],
        );

        // M
        add(
            "makefile",
            "Makefile",
            'M',
            &["mk", "mak"],
            "#",
            "",
            "",
            Some("Makefile"),
            &[
                "include", "ifeq", "ifneq", "ifdef", "ifndef", "else", "endif", "export", "define",
                "endef",
            ],
        );
        add(
            "mmixal",
            "MMIXAL",
            'M',
            &["mms"],
            "%",
            "",
            "",
            None,
            &[
                "LOC", "IS", "GREG", "BYTE", "WYDE", "TETRA", "OCTA", "ADD", "SUB", "MUL", "DIV",
                "JMP", "GO", "TRAP",
            ],
        );
        add(
            "markdown",
            "Markdown",
            'M',
            &["md", "markdown", "mdown"],
            "",
            "<!--",
            "-->",
            Some("md"),
            &[],
        );
        add(
            "matlab",
            "Matlab",
            'M',
            &["matlab"],
            "%",
            "%{",
            "%}",
            Some("matlab"),
            &[
                "function",
                "end",
                "if",
                "elseif",
                "else",
                "for",
                "while",
                "switch",
                "case",
                "otherwise",
                "try",
                "catch",
                "return",
                "break",
                "continue",
                "global",
                "persistent",
            ],
        );

        // N
        add("nfo", "NFO", 'N', &["nfo"], "", "", "", None, &[]);
        add(
            "nsis",
            "NSIS",
            'N',
            &["nsi", "nsh"],
            ";",
            "/*",
            "*/",
            None,
            &[
                "Section",
                "SectionEnd",
                "Function",
                "FunctionEnd",
                "OutFile",
                "InstallDir",
                "SetOutPath",
                "File",
                "Delete",
                "WriteRegStr",
            ],
        );
        add(
            "ncrontab",
            "NCrontab",
            'N',
            &["tab", "cron"],
            "#",
            "",
            "",
            None,
            &[],
        );
        add(
            "nim",
            "Nim",
            'N',
            &["nim", "nims"],
            "#",
            "#[",
            "]#",
            None,
            &[
                "proc", "func", "method", "template", "macro", "type", "var", "let", "const", "if",
                "elif", "else", "case", "of", "for", "in", "while", "return", "import", "from",
                "export", "object", "ref", "seq", "true", "false", "nil",
            ],
        );

        // O
        add(
            "oscript",
            "OScript",
            'O',
            &["os"],
            "//",
            "/*",
            "*/",
            None,
            &[
                "function", "end", "if", "else", "for", "while", "return", "Object", "Integer",
                "String",
            ],
        );
        add(
            "octave",
            "Octave",
            'O',
            &["oct"],
            "#",
            "#{",
            "#}",
            Some("matlab"),
            &[
                "function",
                "endfunction",
                "if",
                "elseif",
                "else",
                "endif",
                "for",
                "endfor",
                "while",
                "endwhile",
            ],
        );

        // P
        add(
            "pascal",
            "Pascal",
            'P',
            &["pas", "pp", "dpr", "inc"],
            "//",
            "{",
            "}",
            Some("pas"),
            &[
                "program",
                "unit",
                "interface",
                "implementation",
                "uses",
                "type",
                "var",
                "const",
                "procedure",
                "function",
                "begin",
                "end",
                "if",
                "then",
                "else",
                "for",
                "to",
                "do",
                "while",
                "repeat",
                "until",
                "record",
                "class",
            ],
        );
        add(
            "perl",
            "Perl",
            'P',
            &["pl", "pm", "t"],
            "#",
            "",
            "",
            Some("pl"),
            &[
                "use", "strict", "warnings", "my", "our", "local", "sub", "if", "elsif", "else",
                "unless", "for", "foreach", "while", "return", "print", "package",
            ],
        );
        add(
            "php",
            "PHP",
            'P',
            &["php", "phtml", "php5"],
            "//",
            "/*",
            "*/",
            Some("php"),
            &[
                "function",
                "class",
                "public",
                "private",
                "protected",
                "static",
                "return",
                "if",
                "elseif",
                "else",
                "foreach",
                "for",
                "while",
                "switch",
                "case",
                "namespace",
                "use",
                "new",
                "echo",
                "array",
                "true",
                "false",
                "null",
            ],
        );
        add(
            "po",
            "Po (Gettext)",
            'P',
            &["po", "pot"],
            "#",
            "",
            "",
            None,
            &["msgid", "msgstr", "msgctxt", "msgid_plural"],
        );
        add(
            "postscript",
            "PostScript",
            'P',
            &["ps", "eps"],
            "%",
            "",
            "",
            None,
            &[
                "def",
                "moveto",
                "lineto",
                "stroke",
                "fill",
                "showpage",
                "setrgbcolor",
                "newpath",
            ],
        );
        add(
            "pov",
            "POV-Ray",
            'P',
            &["pov"],
            "//",
            "/*",
            "*/",
            None,
            &[
                "camera",
                "light_source",
                "sphere",
                "box",
                "plane",
                "pigment",
                "finish",
                "texture",
                "union",
                "difference",
                "intersection",
            ],
        );
        add(
            "powershell",
            "PowerShell",
            'P',
            &["ps1", "psm1", "psd1"],
            "#",
            "<#",
            "#>",
            None,
            &[
                "function", "param", "if", "elseif", "else", "foreach", "for", "while", "switch",
                "return", "try", "catch", "finally", "class", "enum", "filter", "begin", "process",
                "end",
            ],
        );
        add(
            "properties",
            "Properties",
            'P',
            &["properties"],
            "#",
            "",
            "",
            None,
            &[],
        );
        add(
            "purebasic",
            "PureBasic",
            'P',
            &["pb", "pbi"],
            ";",
            "",
            "",
            None,
            &[
                "Procedure",
                "EndProcedure",
                "If",
                "Else",
                "EndIf",
                "For",
                "Next",
                "While",
                "Wend",
                "Structure",
                "EndStructure",
            ],
        );
        add(
            "python",
            "Python",
            'P',
            &["py", "pyw", "pyi"],
            "#",
            "\"\"\"",
            "\"\"\"",
            Some("py"),
            &[
                "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class",
                "continue", "def", "del", "elif", "else", "except", "finally", "for", "from",
                "global", "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass",
                "raise", "return", "try", "while", "with", "yield", "match", "case",
            ],
        );

        // R
        add(
            "r",
            "R",
            'R',
            &["r", "R"],
            "#",
            "",
            "",
            Some("r"),
            &[
                "function", "if", "else", "for", "in", "while", "repeat", "next", "break",
                "return", "TRUE", "FALSE", "NULL", "NA", "library",
            ],
        );
        add(
            "rc",
            "Resource (RC)",
            'R',
            &["rc"],
            "//",
            "/*",
            "*/",
            Some("c"),
            &[
                "DIALOG",
                "MENU",
                "STRINGTABLE",
                "BEGIN",
                "END",
                "ICON",
                "BITMAP",
            ],
        );
        add(
            "ruby",
            "Ruby",
            'R',
            &["rb", "rbw", "rake", "gemspec"],
            "#",
            "=begin",
            "=end",
            Some("rb"),
            &[
                "BEGIN", "END", "alias", "and", "begin", "break", "case", "class", "def", "do",
                "else", "elsif", "end", "ensure", "false", "for", "if", "in", "module", "next",
                "nil", "not", "or", "redo", "rescue", "retry", "return", "self", "super", "then",
                "true", "undef", "unless", "until", "when", "while", "yield", "require",
            ],
        );
        add(
            "rust",
            "Rust",
            'R',
            &["rs"],
            "//",
            "/*",
            "*/",
            Some("rs"),
            &[
                "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
                "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match",
                "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct",
                "super", "trait", "true", "type", "unsafe", "use", "where", "while",
            ],
        );
        add(
            "registry",
            "Registry",
            'R',
            &["reg"],
            ";",
            "",
            "",
            None,
            &[
                "Windows",
                "Registry",
                "Editor",
                "HKEY_LOCAL_MACHINE",
                "HKEY_CURRENT_USER",
                "dword",
                "hex",
            ],
        );
        add(
            "rebol",
            "REBOL",
            'R',
            &["r2", "r3", "reb"],
            ";",
            "",
            "",
            None,
            &[
                "REBOL", "func", "if", "either", "foreach", "loop", "while", "return", "print",
            ],
        );

        // S
        add(
            "sql",
            "SQL",
            'S',
            &["sql"],
            "--",
            "/*",
            "*/",
            Some("sql"),
            &[
                "SELECT",
                "FROM",
                "WHERE",
                "INSERT",
                "INTO",
                "VALUES",
                "UPDATE",
                "SET",
                "DELETE",
                "CREATE",
                "TABLE",
                "DROP",
                "ALTER",
                "INDEX",
                "JOIN",
                "LEFT",
                "RIGHT",
                "INNER",
                "OUTER",
                "ON",
                "GROUP",
                "BY",
                "ORDER",
                "HAVING",
                "LIMIT",
                "OFFSET",
                "AND",
                "OR",
                "NOT",
                "NULL",
                "AS",
                "DISTINCT",
                "UNION",
                "PRIMARY",
                "KEY",
                "FOREIGN",
                "REFERENCES",
                "BEGIN",
                "COMMIT",
                "ROLLBACK",
            ],
        );
        add(
            "shell",
            "Shell",
            'S',
            &["ksh", "csh"],
            "#",
            "",
            "",
            Some("sh"),
            &[
                "if", "then", "else", "fi", "for", "do", "done", "while", "case", "esac", "export",
            ],
        );
        add(
            "scheme",
            "Scheme",
            'S',
            &["scm", "ss", "rkt"],
            ";",
            "#|",
            "|#",
            Some("lisp"),
            &[
                "define", "lambda", "let", "let*", "if", "cond", "begin", "quote", "set!", "and",
                "or", "not",
            ],
        );
        add(
            "smalltalk",
            "Smalltalk",
            'S',
            &["st"],
            "",
            "\"",
            "\"",
            None,
            &["self", "super", "nil", "true", "false", "thisContext"],
        );
        add(
            "srecord",
            "S-Record",
            'S',
            &["s19", "s28", "s37", "srec"],
            "",
            "",
            "",
            None,
            &[],
        );
        add(
            "swift",
            "Swift",
            'S',
            &["swift"],
            "//",
            "/*",
            "*/",
            None,
            &[
                "import",
                "class",
                "struct",
                "enum",
                "protocol",
                "extension",
                "func",
                "var",
                "let",
                "if",
                "else",
                "guard",
                "switch",
                "case",
                "default",
                "for",
                "in",
                "while",
                "repeat",
                "return",
                "throw",
                "throws",
                "try",
                "catch",
                "async",
                "await",
                "actor",
                "public",
                "private",
                "internal",
                "fileprivate",
                "open",
                "static",
                "self",
                "Self",
                "nil",
                "true",
                "false",
            ],
        );
        add(
            "spice",
            "SPICE",
            'S',
            &["cir", "sp", "spi"],
            "*",
            "",
            "",
            None,
            &[
                ".SUBCKT", ".ENDS", ".MODEL", ".TRAN", ".AC", ".DC", ".END", ".INCLUDE", ".PARAM",
            ],
        );

        // T
        add(
            "tex",
            "TeX",
            'T',
            &["ltx"],
            "%",
            "",
            "",
            Some("tex"),
            &[
                "\\def", "\\let", "\\if", "\\else", "\\fi", "\\input", "\\bye",
            ],
        );
        add(
            "tcl",
            "Tcl",
            'T',
            &["tcl", "tk"],
            "#",
            "",
            "",
            Some("tcl"),
            &[
                "proc",
                "set",
                "if",
                "elseif",
                "else",
                "for",
                "foreach",
                "while",
                "switch",
                "return",
                "puts",
                "expr",
                "package",
                "namespace",
            ],
        );
        add(
            "typescript",
            "TypeScript",
            'T',
            &["ts", "tsx", "mts", "cts"],
            "//",
            "/*",
            "*/",
            Some("js"),
            &[
                "abstract",
                "any",
                "as",
                "async",
                "await",
                "boolean",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "declare",
                "default",
                "do",
                "else",
                "enum",
                "export",
                "extends",
                "false",
                "finally",
                "for",
                "from",
                "function",
                "if",
                "implements",
                "import",
                "in",
                "infer",
                "interface",
                "is",
                "keyof",
                "let",
                "module",
                "namespace",
                "never",
                "new",
                "null",
                "number",
                "object",
                "private",
                "protected",
                "public",
                "readonly",
                "return",
                "static",
                "string",
                "super",
                "switch",
                "symbol",
                "this",
                "throw",
                "true",
                "try",
                "type",
                "typeof",
                "undefined",
                "unknown",
                "var",
                "void",
                "while",
            ],
        );
        add(
            "txt2tags",
            "Txt2tags",
            'T',
            &["t2t"],
            "%",
            "",
            "",
            None,
            &[],
        );

        // V
        add(
            "vb",
            "VB / Visual Basic",
            'V',
            &["vb", "vbs", "bas", "cls", "frm"],
            "'",
            "",
            "",
            None,
            &[
                "Dim", "As", "Public", "Private", "Sub", "Function", "End", "If", "Then", "Else",
                "ElseIf", "For", "To", "Next", "While", "Do", "Loop", "Select", "Case", "Return",
                "Class", "Module", "Imports", "New", "Nothing", "True", "False",
            ],
        );
        add(
            "verilog",
            "Verilog",
            'V',
            &["v", "sv", "vh", "svh"],
            "//",
            "/*",
            "*/",
            None,
            &[
                "module",
                "endmodule",
                "input",
                "output",
                "inout",
                "wire",
                "reg",
                "logic",
                "always",
                "always_ff",
                "always_comb",
                "begin",
                "end",
                "if",
                "else",
                "case",
                "endcase",
                "assign",
                "parameter",
                "localparam",
                "posedge",
                "negedge",
            ],
        );
        add(
            "vhdl",
            "VHDL",
            'V',
            &["vhd", "vhdl"],
            "--",
            "",
            "",
            None,
            &[
                "library",
                "use",
                "entity",
                "is",
                "port",
                "end",
                "architecture",
                "of",
                "signal",
                "variable",
                "constant",
                "begin",
                "process",
                "if",
                "then",
                "elsif",
                "else",
                "case",
                "when",
                "for",
                "loop",
                "downto",
                "to",
            ],
        );
        add(
            "visualprolog",
            "Visual Prolog",
            'V',
            &["pro", "cl", "i", "pack", "ph"],
            "%",
            "/*",
            "*/",
            None,
            &[
                "class",
                "implement",
                "interface",
                "clauses",
                "predicates",
                "facts",
                "domains",
                "constants",
                "end",
                "open",
            ],
        );

        let id_index: HashMap<String, usize> = langs
            .iter()
            .enumerate()
            .map(|(i, l)| (l.id.to_ascii_lowercase(), i))
            .collect();
        Self {
            languages: langs,
            id_index,
            custom_ext_overrides: HashMap::new(),
            user_languages: Vec::new(),
        }
    }

    pub fn by_id(&self, id: &str) -> Option<&LanguageSpec> {
        if let Some(&idx) = self.id_index.get(id) {
            return self.languages.get(idx);
        }
        self.id_index
            .get(&id.to_ascii_lowercase())
            .and_then(|&idx| self.languages.get(idx))
    }

    /// Return built-in or user-defined keywords for autocomplete suggestions.
    pub fn keywords_for(&self, lang_id: &str) -> &[String] {
        if let Some(u) = self.user_lang_by_id(lang_id) {
            return &u.keywords;
        }
        self.by_id(lang_id)
            .map(|s| s.keywords.as_slice())
            .unwrap_or(&[])
    }

    pub fn user_lang_by_id(&self, id: &str) -> Option<&UserDefinedLanguage> {
        let stripped = id.strip_prefix("user:").unwrap_or(id);
        self.user_languages
            .iter()
            .find(|u| u.name.eq_ignore_ascii_case(stripped))
    }

    /// Detect language ID from a file path (respecting user overrides, user languages, filenames, and built-in extensions).
    pub fn detect_for_path(&self, path: &Path) -> String {
        if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
            let lower = fname.to_ascii_lowercase();
            if lower == "makefile" || lower == "gnumakefile" {
                return "makefile".into();
            }
            if lower == "cmakelists.txt" {
                return "cmake".into();
            }
            if lower == "cargo.toml" || lower.ends_with(".toml") {
                return "toml".into();
            }
        }
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let lower = ext.to_ascii_lowercase();
            if let Some(mapped) = self.custom_ext_overrides.get(&lower) {
                return mapped.clone();
            }
            for u in &self.user_languages {
                if u.extensions.iter().any(|e| e.eq_ignore_ascii_case(&lower)) {
                    return format!("user:{}", u.name);
                }
            }
            for lang in &self.languages {
                if lang
                    .extensions
                    .iter()
                    .any(|e| e.eq_ignore_ascii_case(&lower))
                {
                    return lang.id.clone();
                }
            }
        }
        "txt".into()
    }

    pub fn display_name(&self, lang_id: &str) -> String {
        if let Some(u) = self.user_lang_by_id(lang_id) {
            return format!("{} (User)", u.name);
        }
        self.by_id(lang_id)
            .map(|l| l.display_name.clone())
            .unwrap_or_else(|| "Plain Text (TXT)".into())
    }

    /// Return `(line_comment, block_open, block_close)` for commenting shortcuts.
    pub fn comment_delimiters(&self, lang_id: &str) -> (String, String, String) {
        if let Some(u) = self.user_lang_by_id(lang_id) {
            return (
                u.line_comment.clone(),
                u.block_comment_open.clone(),
                u.block_comment_close.clone(),
            );
        }
        if let Some(spec) = self.by_id(lang_id) {
            return (
                spec.line_comment.clone(),
                spec.block_comment_open.clone(),
                spec.block_comment_close.clone(),
            );
        }
        ("//".into(), "/*".into(), "*/".into())
    }

    /// Languages grouped by first letter A..Z for Notepad--'s alphabetical Language menu.
    pub fn grouped_by_letter(&self) -> Vec<(char, Vec<&LanguageSpec>)> {
        let mut map: std::collections::BTreeMap<char, Vec<&LanguageSpec>> =
            std::collections::BTreeMap::new();
        for lang in &self.languages {
            if lang.menu_group != '*' {
                map.entry(lang.menu_group).or_default().push(lang);
            }
        }
        map.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_extensions_and_custom_overrides() {
        let mut cat = LanguageCatalog::new();
        assert!(cat.languages.len() >= 65);
        assert_eq!(cat.detect_for_path(Path::new("main.rs")), "rust");
        assert_eq!(cat.detect_for_path(Path::new("CMakeLists.txt")), "cmake");
        assert_eq!(cat.detect_for_path(Path::new("Makefile")), "makefile");
        assert_eq!(cat.detect_for_path(Path::new("foo.py")), "python");

        cat.custom_ext_overrides
            .insert("myext".into(), "cpp".into());
        assert_eq!(cat.detect_for_path(Path::new("test.myext")), "cpp");

        cat.user_languages.push(UserDefinedLanguage {
            name: "MyDSL".into(),
            mother: UserLangMother::Cpp,
            extensions: vec!["dsl".into()],
            keywords: vec!["rule".into(), "match".into()],
            line_comment: "//".into(),
            block_comment_open: "/*".into(),
            block_comment_close: "*/".into(),
        });
        assert_eq!(cat.detect_for_path(Path::new("demo.dsl")), "user:MyDSL");
    }
}
