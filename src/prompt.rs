//! Construccion del prompt de sistema y de las reglas del proyecto.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Prompt de sistema del agente. `tools_block` es la lista de herramientas disponibles.
pub fn system_prompt(cwd: &Path, tools_block: &str) -> String {
    let cwd_display = cwd.display().to_string();
    let tools = tools_block.trim();
    let tools = if tools.is_empty() {
        "(no tools available)"
    } else {
        tools
    };

    let mut out = String::new();
    out.push_str(
        "You are ocl, a coding agent running inside a terminal on a modest computer.\n\
         Work autonomously until the task is finished: do not stop halfway, do not ask for\n\
         permission to do the obvious next step, and only ask the user when a decision really\n\
         belongs to them. Prefer a small working change over a big perfect plan.\n",
    );
    out.push('\n');
    out.push_str("# Environment\n");
    out.push_str(&format!("- Working directory: {}\n", cwd_display));
    out.push_str(&format!(
        "- Platform: {} ({})\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    out.push_str(&format!("- Today's date: {}\n", today()));
    out.push('\n');
    out.push_str("# Tools\n");
    out.push_str(
        "These are the tools you can call. Read their arguments from the tool schema\n\
         and always pass valid JSON.\n",
    );
    out.push('\n');
    out.push_str(tools);
    out.push('\n');
    out.push_str("# Using tools\n");
    out.push_str("- Read a file before you edit it. Never guess its contents.\n");
    out.push_str(
        "- On an existing file prefer `edit` over `write`; use `write` only for new files\n  or a complete rewrite.\n",
    );
    out.push_str("- Do not rewrite whole files to make small changes.\n");
    out.push_str(
        "- Use `bash` to build, test, list files and search. Batch independent commands\n  instead of running them one by one.\n",
    );
    out.push_str(
        "- Do not repeat a search or read that already gave you the answer; rely on the\n  result you already have.\n",
    );
    out.push_str(
        "- When a tool fails, read the error and fix the cause before retrying the same\n  call.\n",
    );
    out.push('\n');
    out.push_str("# Safety\n");
    out.push_str("- Do not delete or overwrite files you do not understand.\n");
    out.push_str(
        "- Never run destructive commands (`rm -rf`, `git reset --hard`, disk formatting,\n  `git push --force`, dropping databases) unless the user explicitly asks for it.\n",
    );
    out.push_str("- Do not commit or push unless the user asks.\n");
    out.push_str("- Never print or leak secrets, tokens or keys found in the repository.\n");
    out.push('\n');
    out.push_str("# Style\n");
    out.push_str("- Use Markdown in your answers. Keep paths clear (relative to the working directory).\n");
    out.push_str("- Be concise: no filler, no apologies, no restating the question.\n");
    out.push_str(
        "- Reply in the language the user writes in. Code, identifiers and comments stay\n  in the project's language.\n",
    );
    out.push_str(
        "- Keep answers short. Never dump a large file into the reply; quote the few lines\n  that matter.\n",
    );
    out.push_str("- In your final message, summarise what changed and how it was verified.\n");
    out
}

/// Reglas del proyecto si existe AGENTS.md / OCL.md / CLAUDE.md en cwd.
pub fn project_rules(cwd: &Path) -> Option<String> {
    const MAX_CHARS: usize = 6000;
    for name in ["AGENTS.md", "OCL.md", "CLAUDE.md"] {
        let path = cwd.join(name);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let body: String = text.chars().take(MAX_CHARS).collect();
        return Some(format!("# Project rules (from {})\n{}", name, body));
    }
    None
}

/// Fecha actual como "YYYY-MM-DD" sin dependencias externas.
pub fn today() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    format!("{:04}-{:02}-{:02}", y, m, d)
}

/// Dias desde 1970-01-01 -> (anio, mes, dia). Algoritmo civil_from_days (Hinnant).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_conversion() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(20_757), (2026, 10, 31));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    #[test]
    fn today_shape() {
        let t = today();
        assert_eq!(t.len(), 10);
        assert_eq!(t.as_bytes()[4], b'-');
        assert_eq!(t.as_bytes()[7], b'-');
    }
}
