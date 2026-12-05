//! The `qr:make` console command (same name, arguments and options as the PHP twin).

use laravel::console::{Console, command};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::data::QrOptions;
use crate::encoder::EncodingInfo;
use crate::error::{InvalidOption, QrError};
use crate::pending::PendingQr;

/// Symfony's `Command::FAILURE`.
const FAILURE: u8 = 1;

/// The longest input read from STDIN (a larger one can't fit a symbol anyway).
const MAX_STDIN_BYTES: u64 = 1 << 20;

/// Render a QR code as SVG.
#[command("qr:make")]
#[allow(clippy::too_many_arguments)] // one parameter per PHP option
pub async fn make(
    /// Text to encode; "-" reads STDIN.
    data: String,
    /// Error correction level: L, M, Q or H.
    #[arg(long)]
    ecc: Option<String>,
    /// Smallest allowed version (1-40).
    #[arg(long = "min-version", allow_hyphen_values = true)]
    min_version: Option<String>,
    /// Largest allowed version (1-40).
    #[arg(long = "max-version", allow_hyphen_values = true)]
    max_version: Option<String>,
    /// Force a mask (0-7).
    #[arg(long, allow_hyphen_values = true)]
    mask: Option<String>,
    /// Width/height in pixels.
    #[arg(long, allow_hyphen_values = true)]
    size: Option<String>,
    /// Quiet zone in modules.
    #[arg(long, allow_hyphen_values = true)]
    margin: Option<String>,
    /// Foreground colour.
    #[arg(long)]
    fg: Option<String>,
    /// Background colour.
    #[arg(long)]
    bg: Option<String>,
    /// Write the SVG to this path.
    #[arg(long)]
    output: Option<String>,
    /// Overwrite the --output file.
    #[arg(long)]
    force: bool,
    /// Print encoding details instead of the SVG.
    #[arg(long)]
    info: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let data = if data == "-" {
        let mut bytes = Vec::new();
        tokio::io::stdin().take(MAX_STDIN_BYTES).read_to_end(&mut bytes).await?;
        stdin_data(bytes)
    } else {
        data.into_bytes()
    };
    let options = Options {
        ecc,
        min_version,
        max_version,
        mask,
        size,
        margin,
        fg,
        bg,
    };
    let pending = match options.apply(crate::qr().text(data)) {
        Ok(pending) => pending,
        Err(error) => {
            console.error(error.to_string());
            return Ok(FAILURE);
        }
    };
    if info {
        return Ok(match pending.info() {
            Ok(info) => {
                print_info(console, &info);
                0
            }
            Err(error) => {
                console.error(error.to_string());
                FAILURE
            }
        });
    }
    let svg = match pending.svg().await {
        Ok(svg) => svg.with_xml_declaration(true).to_markup(),
        Err(error) => {
            console.error(error.to_string());
            return Ok(FAILURE);
        }
    };
    let Some(output) = output.filter(|output| !output.is_empty()) else {
        console.line(svg);
        return Ok(0);
    };
    if !force && tokio::fs::try_exists(&output).await.unwrap_or(false) {
        console.error(format!("[{output}] already exists. Use --force to overwrite it."));
        return Ok(FAILURE);
    }
    if write(&output, &svg, force).await.is_err() {
        // Created by someone else since the check above: still never overwritten.
        if !force && tokio::fs::try_exists(&output).await.unwrap_or(false) {
            console.error(format!("[{output}] already exists. Use --force to overwrite it."));
        } else {
            console.error(format!("Could not write [{output}]."));
        }
        return Ok(FAILURE);
    }
    console.info(format!("QR code written to [{output}]."));
    Ok(0)
}

/// Creates the file and writes it in one step: without `force`, creating fails when the file
/// exists, so a file that appears after the existence check is never truncated.
async fn write(output: &str, contents: &str, force: bool) -> std::io::Result<()> {
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .create_new(!force)
        .truncate(force)
        .open(output)
        .await?;
    file.write_all(contents.as_bytes()).await?;
    file.flush().await
}

struct Options {
    ecc: Option<String>,
    min_version: Option<String>,
    max_version: Option<String>,
    mask: Option<String>,
    size: Option<String>,
    margin: Option<String>,
    fg: Option<String>,
    bg: Option<String>,
}

/// An integer option: `None` when unset or empty, an error for anything but `-?\d+`.
fn integer(value: Option<&String>, name: &str) -> Result<Option<i64>, QrError> {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let digits = crate::php::strip_final_newline(value);
    let unsigned = digits.strip_prefix('-').unwrap_or(digits);
    if !crate::php::is_digits(unsigned) {
        return Err(InvalidOption::Integer(name.to_owned()).into());
    }
    Ok(Some(digits.parse().unwrap_or(if digits.starts_with('-') {
        i64::MIN
    } else {
        i64::MAX
    })))
}

impl Options {
    fn apply(&self, mut pending: PendingQr) -> Result<PendingQr, QrError> {
        if let Some(ecc) = &self.ecc {
            pending = pending.error_correction_named(ecc)?;
        }
        let min = integer(self.min_version.as_ref(), "min-version")?;
        let max = integer(self.max_version.as_ref(), "max-version")?;
        if min.is_some() || max.is_some() {
            let version = |value: Option<i64>| value.map(|value| u8::try_from(value).map_err(|_| value)).transpose();
            match (version(min), version(max)) {
                (Ok(min_version), Ok(max_version)) => {
                    pending = pending.with_options(&QrOptions {
                        min_version,
                        max_version,
                        ..QrOptions::default()
                    })?;
                }
                _ => {
                    return Err(InvalidOption::VersionRange {
                        min: min.unwrap_or(1),
                        max: max.unwrap_or(40),
                    }
                    .into());
                }
            }
        }
        if let Some(mask) = integer(self.mask.as_ref(), "mask")? {
            let mask = u8::try_from(mask).map_err(|_| InvalidOption::Mask(mask))?;
            pending = pending.mask(Some(mask))?;
        }
        if let Some(size) = integer(self.size.as_ref(), "size")? {
            let pixels = u32::try_from(size).map_err(|_| InvalidOption::Size(size))?;
            pending = pending.size(Some(pixels))?;
        }
        if let Some(margin) = integer(self.margin.as_ref(), "margin")? {
            let modules = u32::try_from(margin).map_err(|_| InvalidOption::Margin(margin))?;
            pending = pending.margin(modules)?;
        }
        if let Some(fg) = &self.fg {
            pending = pending.foreground(fg)?;
        }
        if let Some(bg) = &self.bg {
            pending = pending.background(bg)?;
        }
        Ok(pending)
    }
}

fn print_info(console: &mut Console, info: &EncodingInfo) {
    let segments: Vec<String> = info
        .segments
        .iter()
        .map(|segment| format!("{} ×{}", segment.mode.key(), segment.character_count))
        .collect();
    let penalties: Vec<String> = info.mask_penalties.iter().map(ToString::to_string).collect();
    let rows = [
        ("Version", info.version.to_string()),
        (
            "Error correction",
            format!(
                "{}{}",
                info.error_correction.as_str(),
                if info.error_correction_boosted {
                    " (boosted)"
                } else {
                    ""
                }
            ),
        ),
        ("Mask", info.mask.to_string()),
        ("Segments", segments.join(", ")),
        ("Data bits", format!("{} / {}", info.data_bits, info.capacity_bits)),
        (
            "ECI",
            info.eci_designator
                .map_or_else(|| "none".to_owned(), |designator| designator.to_string()),
        ),
        (
            "Mask penalties",
            if penalties.is_empty() {
                "forced".to_owned()
            } else {
                penalties.join(" ")
            },
        ),
    ];
    for (label, value) in rows {
        console.line(format!("{label}: {value}"));
    }
}

/// The STDIN payload: PHP `rtrim($data, "\r\n")` on the raw bytes, so non-UTF-8 input (Latin-1,
/// Shift JIS, binary) is encoded as it is.
fn stdin_data(mut bytes: Vec<u8>) -> Vec<u8> {
    while bytes.last().is_some_and(|byte| matches!(byte, b'\r' | b'\n')) {
        bytes.pop();
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stdin_keeps_the_raw_bytes_and_strips_trailing_newlines() {
        assert_eq!(stdin_data(b"HELLO\r\n\n".to_vec()), b"HELLO".to_vec());
        // Latin-1 "café" and a Shift JIS byte pair: passed on as they are, like PHP.
        assert_eq!(
            stdin_data(vec![b'c', b'a', b'f', 0xE9, b'\n']),
            vec![b'c', b'a', b'f', 0xE9]
        );
        assert_eq!(stdin_data(vec![0x82, 0xA0, b'\r']), vec![0x82, 0xA0]);
        assert_eq!(stdin_data(b"\r\nA\n\r".to_vec()), b"\r\nA".to_vec());
        assert_eq!(stdin_data(b"\n\n".to_vec()), Vec::<u8>::new());
    }
}
