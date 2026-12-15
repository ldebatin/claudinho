//! Quanto do contexto a sessão está usando, lido do transcript do Claude Code.
//!
//! Cada resposta do Claude no transcript (`~/.claude/projects/.../<sessão>.jsonl`)
//! traz o `usage` com os tokens de entrada (incluindo cache) e saída; a soma é o
//! tamanho atual da conversa. Cada compactação automática deixa uma linha
//! `compact_boundary` com `preTokens` (onde ela disparou) e `postTokens`.
//!
//! O tamanho da janela não aparece no transcript e varia por sessão (o mesmo
//! modelo pode compactar perto de 200 mil ou de 800 mil tokens). Por isso o
//! limite usado para o percentual é o da última compactação automática da
//! própria sessão; sem ela, só o total de tokens é conhecido.
//!
//! O transcript também diz em que worktree as ferramentas mexeram por último
//! (caminhos absolutos no `tool_use`). Assim o título da sessão volta certo
//! mesmo depois de o app reiniciar, sem esperar o próximo comando na worktree.
//!
//! A leitura é incremental: guarda até onde já leu cada arquivo e só processa
//! o que foi acrescentado.

use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{LazyLock, Mutex};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    /// Tokens na conversa depois da última resposta (ou da última compactação).
    pub tokens: Option<u64>,
    /// Onde a última compactação automática disparou (limite aprendido).
    pub compact_at: Option<u64>,
    /// Quantas compactações o transcript já registrou.
    pub compactions: u32,
    /// Raiz da última worktree em que as ferramentas mexeram.
    pub work_root: Option<std::path::PathBuf>,
}

#[derive(Default)]
struct Reader {
    offset: u64,
    /// Linha incompleta no fim da última leitura.
    rest: Vec<u8>,
    usage: Usage,
}

static READERS: LazyLock<Mutex<HashMap<String, Reader>>> = LazyLock::new(Default::default);

/// Lê o que foi acrescentado ao transcript e devolve o uso atual.
pub fn read(path: &str) -> Option<Usage> {
    if path.is_empty() {
        return None;
    }
    let mut readers = READERS.lock().unwrap();
    let r = readers.entry(path.to_string()).or_default();
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len < r.offset {
        // Arquivo recriado: começa de novo.
        *r = Reader::default();
    }
    if len > r.offset {
        file.seek(SeekFrom::Start(r.offset)).ok()?;
        let mut buf = Vec::with_capacity((len - r.offset) as usize);
        file.take(len - r.offset).read_to_end(&mut buf).ok()?;
        r.offset += buf.len() as u64;
        let mut data = std::mem::take(&mut r.rest);
        data.extend_from_slice(&buf);
        let complete = match data.iter().rposition(|&b| b == b'\n') {
            Some(i) => {
                r.rest = data.split_off(i + 1);
                data
            }
            None => {
                r.rest = data;
                Vec::new()
            }
        };
        for line in complete.split(|&b| b == b'\n') {
            apply_line(&mut r.usage, line);
        }
    }
    Some(r.usage.clone())
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn apply_line(u: &mut Usage, line: &[u8]) {
    // Filtro barato antes de interpretar o JSON (a maioria das linhas não interessa).
    let is_usage = contains(line, b"\"usage\"");
    let is_compact = contains(line, b"compact_boundary");
    let is_tool = contains(line, b"\"tool_use\"");
    if !is_usage && !is_compact && !is_tool {
        return;
    }
    let Ok(e) = serde_json::from_slice::<Value>(line) else { return };
    if e.get("isSidechain").and_then(Value::as_bool) == Some(true) {
        return; // subagente: tem o próprio contexto
    }
    if is_compact && e.get("subtype").and_then(Value::as_str) == Some("compact_boundary") {
        let meta = &e["compactMetadata"];
        u.compactions += 1;
        if meta["trigger"].as_str() == Some("auto") {
            u.compact_at = meta["preTokens"].as_u64().or(u.compact_at);
        }
        u.tokens = meta["postTokens"].as_u64().or(u.tokens);
        return;
    }
    if e.get("type").and_then(Value::as_str) == Some("assistant") {
        let usage = &e["message"]["usage"];
        let n = |k: &str| usage[k].as_u64().unwrap_or(0);
        let total = n("input_tokens") + n("cache_creation_input_tokens") + n("cache_read_input_tokens") + n("output_tokens");
        if total > 0 {
            u.tokens = Some(total);
        }
        if is_tool {
            let blocks = e["message"]["content"].as_array().into_iter().flatten();
            for b in blocks.filter(|b| b["type"] == "tool_use") {
                if let Some(root) = crate::state::worktree_in(&b["input"]) {
                    u.work_root = Some(root);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn assistant(input: u64, cache_read: u64, output: u64) -> String {
        format!(
            r#"{{"type":"assistant","isSidechain":false,"message":{{"model":"m","usage":{{"input_tokens":{input},"cache_creation_input_tokens":0,"cache_read_input_tokens":{cache_read},"output_tokens":{output}}}}}}}"#
        )
    }

    #[test]
    fn le_tokens_e_compactacao_de_forma_incremental() {
        let path = std::env::temp_dir().join(format!("claudinho-ctx-{}.jsonl", std::process::id()));
        let p = path.to_str().unwrap();
        let mut f = File::create(&path).unwrap();
        writeln!(f, r#"{{"type":"user","message":{{"content":"oi"}}}}"#).unwrap();
        writeln!(f, "{}", assistant(10, 150_000, 500)).unwrap();
        f.flush().unwrap();
        let u = read(p).unwrap();
        assert_eq!(u.tokens, Some(150_510));
        assert_eq!(u.compact_at, None);

        // Subagente não conta; linha incompleta espera o resto.
        writeln!(f, r#"{{"type":"assistant","isSidechain":true,"message":{{"usage":{{"input_tokens":999999}}}}}}"#).unwrap();
        write!(f, r#"{{"type":"system","subtype":"compact_boundary","compactMetadata":{{"trigger":"auto","#).unwrap();
        f.flush().unwrap();
        assert_eq!(read(p).unwrap().tokens, Some(150_510));

        writeln!(f, r#""preTokens":204434,"postTokens":21903}}}}"#).unwrap();
        f.flush().unwrap();
        let u = read(p).unwrap();
        assert_eq!(u.tokens, Some(21_903));
        assert_eq!(u.compact_at, Some(204_434));
        assert_eq!(u.compactions, 1);

        writeln!(f, "{}", assistant(5, 30_000, 200)).unwrap();
        f.flush().unwrap();
        let u = read(p).unwrap();
        assert_eq!(u.tokens, Some(30_205));
        assert_eq!(u.compact_at, Some(204_434), "o limite aprendido continua valendo");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn compactacao_manual_nao_vira_limite() {
        let mut u = Usage::default();
        apply_line(
            &mut u,
            br#"{"type":"system","subtype":"compact_boundary","compactMetadata":{"trigger":"manual","preTokens":90000,"postTokens":8000}}"#,
        );
        assert_eq!(u.compact_at, None);
        assert_eq!(u.tokens, Some(8000));
    }

    #[test]
    fn ultima_worktree_usada_vem_do_transcript() {
        let root = std::env::temp_dir().join(format!("claudinho-ctx-wt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let gd = root.join("repo/.git/worktrees/48494");
        let wt = root.join("cards/48494");
        std::fs::create_dir_all(&gd).unwrap();
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::write(gd.join("HEAD"), "ref: refs/heads/feature/48494\n").unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", gd.display())).unwrap();
        let path = root.join("t.jsonl");
        let mut f = File::create(&path).unwrap();
        let tool = |input: serde_json::Value| {
            serde_json::json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Bash", "input": input}], "usage": {"input_tokens": 5}}}).to_string()
        };
        writeln!(f, "{}", tool(serde_json::json!({"command": format!("cd {}/Libs && mvn test", wt.display())}))).unwrap();
        // Depois, comandos fora de worktree não apagam a última worktree.
        writeln!(f, "{}", tool(serde_json::json!({"command": "curl -s https://exemplo /tmp/x"}))).unwrap();
        f.flush().unwrap();
        let u = read(path.to_str().unwrap()).unwrap();
        assert_eq!(u.work_root.as_deref(), Some(wt.as_path()));
        let _ = std::fs::remove_dir_all(&root);
    }
}
