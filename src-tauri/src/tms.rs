//! Regras do TranspoFrete, o TMS da Lincros.
//!
//! Quando um teste ou a execução da aplicação falha num projeto do TMS, o
//! mascote é atropelado pelo caminhão (cena "truck"). Nos outros projetos, nada.
//!
//! O projeto é reconhecido pelo repositório Git, não pelo nome da pasta, que
//! muda de máquina para máquina (ex.: `transpofrete/`, `TMS/`, worktrees).

use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{LazyLock, Mutex};

/// Pastas que só existem na raiz do repositório do TMS (plano B, sem Git).
const MARKERS: &[&str] = &["TranspoFreteBase", "TranspoFreteWeb"];

/// Remote do repositório do TMS no Azure DevOps (organização lincros-sa,
/// projeto TMS, repositório TMS), em qualquer formato:
///   https://dev.azure.com/lincros-sa/TMS/_git/TMS
///   https://lincros-sa@dev.azure.com/lincros-sa/TMS/_git/TMS
///   git@ssh.dev.azure.com:v3/lincros-sa/TMS/TMS
///   https://lincros-sa.visualstudio.com/TMS/_git/TMS
static REMOTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)lincros-sa(?:/|\.visualstudio\.com/)(?:.*/)?tms/(?:_git/)?tms(?:\.git)?/?$").unwrap()
});

/// Comandos que rodam testes, compilam/empacotam (o Maven roda os testes junto)
/// ou sobem a aplicação. Ler logs (`tail catalina.out`), `grep` etc. não contam.
static RUN_CMD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?xi)
        \b(?:mvnw?|mvnd)\b[^\n;&|]*\b(?:test|verify|install|package|integration-test|surefire:test|failsafe:\w+|spring-boot:run|exec:java|jetty:run|tomcat7?:run|cargo:run)\b
      | \bgradlew?\b[^\n;&|]*\b(?:test|check|build|bootRun|run|integrationTest)\b
      | \bplaywright\s+test\b
      | \b(?:pytest|jest|vitest|mocha|karma)\b
      | \b(?:npm|pnpm|yarn|bun)\s+(?:run\s+)?(?:test|e2e|start|dev|serve)\b
      | \b(?:catalina|startup|tms-tomcat)\.sh\s+(?:start|run|jpda)\b
      | \bjava\s+(?:[^\n;&|]*\s)?-jar\b
      | \bdocker[\s-]compose\b[^\n;&|]*\bup\b
      | \b(?:python3?|node|tsx|ts-node)\s+\S*test\S*
      ",
    )
    .unwrap()
});

/// Sinais de falha na saída, para quando o código de saída se perde num pipe
/// (ex.: `mvn test | tail -30` termina com 0 mesmo com testes quebrados).
static FAILURE_OUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?m)BUILD FAILURE|BUILD FAILED|FAILURE: Build failed|There (?:are|were) test failures|Tests run: \d+, Failures: [1-9]|Tests run: \d+, Failures: \d+, Errors: [1-9]|^\s*[1-9]\d* failed\b|^=+ .*\b[1-9]\d* failed\b|^Tests?:? .*\b[1-9]\d* failed\b|^Test Files .*\b[1-9]\d* failed\b|^npm (?:ERR!|error)|APPLICATION FAILED TO START|Application run failed|startup failed due to previous errors|One or more listeners failed to start|Address already in use",
    )
    .unwrap()
});

static CACHE: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Default::default);

/// O diretório pertence ao repositório do TMS? (resultado guardado por pasta)
pub fn is_tms(cwd: &str) -> bool {
    if cwd.is_empty() {
        return false;
    }
    if let Some(&known) = CACHE.lock().unwrap().get(cwd) {
        return known;
    }
    let found = by_git_remote(cwd) || by_markers(Path::new(cwd));
    CACHE.lock().unwrap().insert(cwd.to_string(), found);
    found
}

fn by_git_remote(cwd: &str) -> bool {
    Command::new("git")
        .args(["-C", cwd, "remote", "-v"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .is_some_and(|out| remote_matches(&out))
}

fn remote_matches(remote_v: &str) -> bool {
    remote_v
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .any(|url| REMOTE.is_match(url))
}

/// Sobe até 8 níveis procurando a raiz do TMS pelas pastas dos módulos.
fn by_markers(start: &Path) -> bool {
    let mut dir: Option<PathBuf> = Some(start.to_path_buf());
    for _ in 0..8 {
        let Some(d) = dir else { return false };
        if MARKERS.iter().all(|m| d.join(m).is_dir()) {
            return true;
        }
        dir = d.parent().map(Path::to_path_buf);
    }
    false
}

/// O evento é a falha de um teste ou da execução da aplicação?
/// Vale para `PostToolUse` (saída com sinais de falha) e `PostToolUseFailure`
/// (comando terminou com erro). Só olha o Bash; tarefas em segundo plano não
/// têm resultado neste momento e ficam de fora.
pub fn is_run_failure(ev: &Value) -> bool {
    let event = ev.get("hook_event_name").and_then(Value::as_str).unwrap_or("");
    if ev.get("tool_name").and_then(Value::as_str) != Some("Bash") {
        return false;
    }
    let input = ev.get("tool_input").unwrap_or(&Value::Null);
    if input.get("run_in_background").and_then(Value::as_bool) == Some(true) {
        return false;
    }
    let cmd = input.get("command").and_then(Value::as_str).unwrap_or("");
    if !RUN_CMD.is_match(cmd) {
        return false;
    }
    match event {
        "PostToolUseFailure" => ev.get("is_interrupt").and_then(Value::as_bool) != Some(true),
        "PostToolUse" => {
            let resp = ev.get("tool_response").unwrap_or(&Value::Null);
            ["stdout", "stderr"]
                .iter()
                .filter_map(|k| resp.get(*k).and_then(Value::as_str))
                .any(|text| FAILURE_OUT.is_match(text))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reconhece_os_remotes_do_tms() {
        for url in [
            "https://dev.azure.com/lincros-sa/TMS/_git/TMS",
            "https://lincros-sa@dev.azure.com/lincros-sa/TMS/_git/TMS",
            "git@ssh.dev.azure.com:v3/lincros-sa/TMS/TMS",
            "https://lincros-sa.visualstudio.com/TMS/_git/TMS",
            "https://lincros-sa.visualstudio.com/DefaultCollection/TMS/_git/TMS",
        ] {
            assert!(remote_matches(&format!("origin\t{url} (fetch)")), "{url}");
        }
        for url in [
            "https://dev.azure.com/lincros-sa/TMS/_git/TMS-Docs",
            "https://dev.azure.com/lincros-sa/Routing/_git/Routing",
            "https://github.com/alguem/TMS",
        ] {
            assert!(!remote_matches(&format!("origin\t{url} (fetch)")), "{url}");
        }
    }

    fn bash(event: &str, cmd: &str, extra: Value) -> Value {
        let mut ev = json!({
            "hook_event_name": event,
            "tool_name": "Bash",
            "tool_input": { "command": cmd },
        });
        for (k, v) in extra.as_object().unwrap() {
            ev[k] = v.clone();
        }
        ev
    }

    #[test]
    fn falha_de_teste_ou_execucao_dispara() {
        let f = |cmd| bash("PostToolUseFailure", cmd, json!({ "error": "Exit code 1" }));
        assert!(is_run_failure(&f("mvn -o test -pl ../TranspoFreteTest -Dtest=CTeTest")));
        assert!(is_run_failure(&f("cd x && mvn clean install -DskipTests")));
        assert!(is_run_failure(&f("npx playwright test tests/card-4.spec.ts")));
        assert!(is_run_failure(&f("~/projetos/lincros/tomcat-vscode/bin/tms-tomcat.sh start > log 2>&1")));
        assert!(is_run_failure(&f("./gradlew test")));
    }

    #[test]
    fn falha_escondida_por_pipe_dispara() {
        let ev = bash(
            "PostToolUse",
            "mvn test -pl ../TranspoFreteTest | tail -30",
            json!({ "tool_response": { "stdout": "[ERROR] Tests run: 12, Failures: 2, Errors: 0\n[INFO] BUILD FAILURE", "stderr": "" } }),
        );
        assert!(is_run_failure(&ev));
        let ok = bash(
            "PostToolUse",
            "mvn test | tail -30",
            json!({ "tool_response": { "stdout": "Tests run: 12, Failures: 0, Errors: 0\nBUILD SUCCESS" } }),
        );
        assert!(!is_run_failure(&ok));
        let pw = bash(
            "PostToolUse",
            "npx playwright test 2>&1 | tail",
            json!({ "tool_response": { "stdout": "  3 passed (20s)\n  1 failed\n" } }),
        );
        assert!(is_run_failure(&pw));
    }

    #[test]
    fn outros_comandos_nao_disparam() {
        let f = |cmd| bash("PostToolUseFailure", cmd, json!({ "error": "Exit code 1" }));
        assert!(!is_run_failure(&f("grep -rn SEVERE catalina.out")));
        assert!(!is_run_failure(&f("tail -50 tomcat-vscode/logs/catalina.out")));
        assert!(!is_run_failure(&f("ls TranspoFreteTest")));
        let interrompido = bash("PostToolUseFailure", "mvn test", json!({ "is_interrupt": true }));
        assert!(!is_run_failure(&interrompido));
        let fundo = json!({
            "hook_event_name": "PostToolUseFailure", "tool_name": "Bash",
            "tool_input": { "command": "mvn test", "run_in_background": true }
        });
        assert!(!is_run_failure(&fundo));
    }

    #[test]
    fn reconhece_a_raiz_pelas_pastas() {
        let root = std::env::temp_dir().join(format!("claudinho-tms-{}", std::process::id()));
        for m in MARKERS {
            std::fs::create_dir_all(root.join(m)).unwrap();
        }
        let sub = root.join("TranspoFreteLibs/src");
        std::fs::create_dir_all(&sub).unwrap();
        assert!(by_markers(&sub));
        assert!(!by_markers(&std::env::temp_dir()));
        let _ = std::fs::remove_dir_all(&root);
    }
}
