//! Salida de terminal minima: prefijos de texto, color opcional.

use std::io::{stdin, stdout, Write};

const DIM: &str = "\x1b[2m";
const CYAN: &str = "\x1b[36m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const RED: &str = "\x1b[31m";
const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";

pub struct Ui {
    pub color: bool,
}

impl Ui {
    pub fn new() -> Ui {
        Ui {
            color: env_wants_color(),
        }
    }

    /// Cabecera del arranque: nombre, resumen y directorio de trabajo.
    pub fn banner(&self, summary: &str, cwd: &str) {
        self.header("ocl");
        if !summary.is_empty() {
            self.info(summary);
        }
        self.dim(&format!("cwd {}", cwd));
    }

    pub fn info(&self, msg: &str) {
        self.line(&self.paint(CYAN, "·"), msg);
    }

    pub fn ok(&self, msg: &str) {
        self.line(&self.paint(GREEN, "✔"), msg);
    }

    pub fn warn(&self, msg: &str) {
        self.line(&self.paint(YELLOW, "!"), msg);
    }

    pub fn error(&self, msg: &str) {
        self.line(&self.paint(RED, "✘"), msg);
    }

    pub fn dim(&self, msg: &str) {
        println!("{}", self.paint(DIM, msg));
    }

    /// Lee una linea de stdin (recorta `\r\n`). `None` significa EOF (fin de la entrada).
    pub fn prompt(&self) -> Option<String> {
        self.ask("ocl> ")
    }

    /// Pide una linea con una etiqueta propia (usado por `/connect`).
    pub fn ask(&self, label: &str) -> Option<String> {
        print!("{}", self.paint(BOLD, label));
        let _ = stdout().flush();
        let mut buf = String::new();
        match stdin().read_line(&mut buf) {
            Ok(0) | Err(_) => {
                println!();
                None
            }
            Ok(_) => Some(buf.trim_end_matches(['\r', '\n']).to_string()),
        }
    }

    pub fn tool_start(&self, name: &str, args_preview: &str) {
        let args = args_preview.trim();
        let head = self.paint(DIM, "->");
        if args.is_empty() {
            println!("{} {}", head, name);
        } else {
            println!("{} {}: {}", head, name, self.paint(DIM, args));
        }
    }

    pub fn tool_end(&self, ok: bool, ms: u128) {
        let mark = if ok {
            self.paint(GREEN, "ok")
        } else {
            self.paint(RED, "err")
        };
        println!("{} {} {}ms", self.paint(DIM, "<-"), mark, ms);
    }

    /// Imprime un trozo tal cual, sin salto de linea y sin buffering extra.
    pub fn stream(&self, text: &str) {
        print!("{}", text);
        let _ = stdout().flush();
    }

    pub fn newline(&self) {
        println!();
    }

    /// Linea de seccion con color.
    pub fn header(&self, msg: &str) {
        if self.color {
            println!("{}{}{}{}", BOLD, CYAN, msg, RESET);
        } else {
            println!("{}", msg);
        }
    }

    // --- internos ---

    fn paint(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("{}{}{}", code, text, RESET)
        } else {
            text.to_string()
        }
    }

    fn line(&self, mark: &str, msg: &str) {
        println!("{} {}", mark, msg);
    }
}

/// Color activo si `OCL_COLOR=1`, o si no hay `NO_COLOR` y el entorno es de terminal.
fn env_wants_color() -> bool {
    if let Ok(v) = std::env::var("OCL_COLOR") {
        let v = v.trim();
        if v == "1" || v.eq_ignore_ascii_case("true") {
            return true;
        }
    }
    if std::env::var_os("NO_COLOR").is_some() {
        return false;
    }
    let term_ok = std::env::var("TERM").map(|t| !t.trim().is_empty()).unwrap_or(false);
    if cfg!(windows) {
        term_ok || std::env::var_os("WT_SESSION").is_some()
    } else {
        term_ok
    }
}
