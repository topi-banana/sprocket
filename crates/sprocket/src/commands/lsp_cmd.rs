use std::io::{Read, Write};

use anyhow::{Context as _, Result};

use sprocket_lsp::{FrameDecoder, LspConfig, Server, encode_message};

use super::Context as CommandContext;
use super::args::LspArgs;

#[allow(clippy::significant_drop_tightening)]
pub(super) fn run(context: CommandContext<'_>, _args: &LspArgs) -> Result<()> {
    let config = LspConfig {
        linter: crate::lint_config::load(context.manifest_path, context.target_dir)?,
        ..LspConfig::default()
    };
    let mut server = Server::new(config);
    let mut decoder = FrameDecoder::new();
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut input = stdin.lock();
    let mut output = stdout.lock();
    let mut buffer = [0u8; 4096];
    loop {
        let read = input
            .read(&mut buffer)
            .context("failed to read from stdin")?;
        if read == 0 {
            break;
        }
        let messages = decoder.push(&buffer[..read]);
        for message in messages {
            for response in server.handle_message(&message) {
                output
                    .write_all(&encode_message(&response))
                    .context("failed to write to stdout")?;
                output.flush().context("failed to flush stdout")?;
            }
            if server.is_exit_requested() {
                return Ok(());
            }
        }
    }
    Ok(())
}
