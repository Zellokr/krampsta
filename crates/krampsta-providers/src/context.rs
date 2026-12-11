//! Keeping a run inside the model's context window. [`trim_history`](crate::steps::trim_history)
//! only drops earlier turns, so a run that reads and searches a lot grows its own turn until the
//! server refuses it. An engine that knows the window ([`window`]: llama.cpp says it) sums up
//! the run before a request that would come near it ([`Fill`]), and any engine sums up and
//! retries once when the server answers that the request no longer fits.

use std::time::Duration;

use crate::access::Endpoint;
use crate::http;

/// Bytes per token, rounded down so the estimate errs on the side of more tokens (code and
/// JSON run at three to four bytes per token).
pub const BYTES_PER_TOKEN: usize = 3;
/// A tool's result in a summary's transcript keeps at most this much: the summary needs what
/// was found, not every line of it.
const RESULT_MAX: usize = 4 * 1024;
/// How long asking a local server its context may take.
const PROPS_TIMEOUT: Duration = Duration::from_secs(3);

/// The context window of the model behind `endpoint`, in tokens, when the server says it:
/// llama.cpp answers `GET /props` with `default_generation_settings.n_ctx` (per slot). Only
/// servers on this machine are asked, so no remote API gets a stray request.
pub async fn window(client: &reqwest::Client, endpoint: &Endpoint) -> Option<u64> {
    if !is_local(&endpoint.base_url) {
        return None;
    }
    let root = endpoint.base_url.trim_end_matches('/').trim_end_matches("/v1");
    let request = client.get(format!("{root}/props")).headers(endpoint.headers.clone());
    let props = http::get_json(request, PROPS_TIMEOUT).await.ok()?;
    props["default_generation_settings"]["n_ctx"].as_u64().filter(|&n| n > 0)
}

fn is_local(base_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(base_url) else { return false };
    let Some(host) = url.host_str() else { return false };
    let ip = host.trim_start_matches('[').trim_end_matches(']').parse::<std::net::IpAddr>();
    host == "localhost" || host.ends_with(".localhost") || ip.is_ok_and(|ip| ip.is_loopback())
}

/// Whether a request of `tokens` comes near a window of `window` tokens: past 80 %, which
/// leaves the rest for the reply and for the estimate's error.
pub fn near_full(tokens: u64, window: u64) -> bool {
    tokens >= window / 5 * 4
}

/// How full the next request will be: the prompt tokens the last one counted, what it wrote
/// back and what was added since; or, before any count, the bytes of the whole request.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fill {
    counted: Option<(u64, u64)>,
    added: usize,
}

impl Fill {
    /// A request came back counting `input` prompt and `output` reply tokens (zero: no count).
    pub fn counted(&mut self, input: u64, output: u64) {
        self.counted = (input > 0).then_some((input, output));
        self.added = 0;
    }

    /// Messages of `bytes` were added to the conversation since the last request.
    pub fn added(&mut self, bytes: usize) {
        self.added += bytes;
    }

    /// The conversation was replaced (summed up): its next size is unknown until counted.
    pub fn reset(&mut self) {
        *self = Fill::default();
    }

    /// The next request's estimated prompt tokens, with `total_bytes` the whole conversation.
    pub fn tokens(&self, total_bytes: usize) -> u64 {
        let tokens = |bytes: usize| u64::try_from(bytes / BYTES_PER_TOKEN).unwrap_or(u64::MAX);
        match self.counted {
            Some((input, output)) => input.saturating_add(output).saturating_add(tokens(self.added)),
            None => tokens(total_bytes),
        }
    }
}

/// A conversation as notes for the summary request: who said or did what, in order, after the
/// request the run is for ([`pin`](Self::pin)), which a cut never takes.
#[derive(Default)]
pub struct Transcript {
    pinned: String,
    out: String,
}

impl Transcript {
    /// The request the run is for, first and always whole (up to a quarter of the notes): a
    /// summary that lost it once had to say the task was "in the omitted part".
    pub fn pin(&mut self, text: &str) {
        self.pinned = format!("The request this run is for:\n{text}");
    }

    pub fn push(&mut self, who: &str, text: &str) {
        if text.is_empty() {
            return;
        }
        if !self.out.is_empty() {
            self.out.push_str("\n\n");
        }
        self.out.push_str(who);
        self.out.push_str(": ");
        self.out.push_str(text);
    }

    /// A tool's result, its start if it is long.
    pub fn result(&mut self, output: &str) {
        if output.len() <= RESULT_MAX {
            return self.push("Result", output);
        }
        let mut end = RESULT_MAX;
        while !output.is_char_boundary(end) {
            end -= 1;
        }
        let short = format!("{}\n[… {} more bytes left out]", &output[..end], output.len() - end);
        self.push("Result", &short);
    }

    pub fn is_empty(&self) -> bool {
        self.out.is_empty()
    }

    /// The notes in about `max` bytes: the pinned request (its start, if it takes more than a
    /// quarter), then the newest part of the rest.
    pub fn finish(mut self, max: usize) -> String {
        let mut pinned = std::mem::take(&mut self.pinned);
        if pinned.len() > max / 4 {
            let mut end = max / 4;
            while !pinned.is_char_boundary(end) {
                end -= 1;
            }
            pinned.truncate(end);
            pinned.push_str(" […]");
        }
        let max = max.saturating_sub(pinned.len());
        if self.out.len() > max {
            let mut cut = self.out.len() - max;
            while !self.out.is_char_boundary(cut) {
                cut += 1;
            }
            self.out.replace_range(..cut, "[the oldest part of the conversation is left out]\n");
        }
        if pinned.is_empty() { self.out } else { format!("{pinned}\n\n{}", self.out) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_servers_on_this_machine_are_asked_their_context() {
        assert!(is_local("http://127.0.0.1:9931/v1"));
        assert!(is_local("http://localhost:11434/v1"));
        assert!(is_local("http://[::1]:8080/v1"));
        assert!(!is_local("https://api.openai.com/v1"));
        assert!(!is_local("http://192.168.1.143:8080/v1"));
        assert!(!is_local("not a url"));
    }

    #[test]
    fn the_fill_counts_from_the_last_request_and_what_came_since() {
        let mut fill = Fill::default();
        assert_eq!(fill.tokens(3000), 1000, "no count yet: the bytes");
        fill.counted(40_000, 500);
        fill.added(30_000);
        assert_eq!(fill.tokens(1), 50_500);
        assert!(near_full(fill.tokens(1), 60_000));
        assert!(!near_full(fill.tokens(1), 65_536));
        fill.reset();
        assert_eq!(fill.tokens(300), 100);
        fill.counted(0, 0);
        assert_eq!(fill.tokens(30), 10, "a server that counts nothing: the bytes");
    }

    #[test]
    fn a_transcript_shortens_long_results_and_keeps_its_newest_part() {
        let mut notes = Transcript::default();
        notes.push("User", "read main.rs");
        notes.push("Krampsta", "");
        notes.result(&"línea\n".repeat(2000));
        let text = notes.finish(usize::MAX);
        assert!(text.starts_with("User: read main.rs\n\nResult: línea"));
        assert!(text.contains("more bytes left out]"));
        assert!(text.len() < RESULT_MAX + 100);

        let mut notes = Transcript::default();
        notes.push("User", &"á".repeat(1000));
        notes.push("Krampsta", "done");
        let text = notes.finish(100);
        assert!(text.starts_with("[the oldest part"));
        assert!(text.ends_with("Krampsta: done"));
    }

    #[test]
    fn a_cut_never_takes_the_pinned_request() {
        let mut notes = Transcript::default();
        notes.pin("read these 8 files");
        notes.push("Result", &"x".repeat(5000));
        notes.push("Krampsta", "done");
        let text = notes.finish(400);
        assert!(text.starts_with("The request this run is for:\nread these 8 files\n\n[the oldest part"), "{text}");
        assert!(text.ends_with("Krampsta: done") && text.len() < 500, "{}", text.len());

        let mut notes = Transcript::default();
        notes.pin(&"ñ".repeat(1000));
        notes.push("Krampsta", "done");
        let text = notes.finish(400);
        assert!(text.contains(" […]\n\n") && text.ends_with("Krampsta: done"), "a long request keeps its start");
    }
}
