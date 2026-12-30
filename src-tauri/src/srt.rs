#[derive(Debug, PartialEq, Eq)]
struct Cue {
    start_ms: u64,
    end_ms: u64,
    text: String,
}

pub(crate) struct MergedSrt {
    pub(crate) content: String,
    pub(crate) watermark_count: usize,
}

fn parse_timestamp(value: &str) -> Result<u64, String> {
    let (clock, millis) = value
        .trim()
        .split_once(',')
        .ok_or_else(|| format!("Timestamp SRT tidak valid: {value}"))?;
    if millis.len() != 3 || !millis.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("Milidetik SRT harus tiga digit: {value}"));
    }
    let mut clock_parts = clock.split(':');
    let hours = clock_parts
        .next()
        .ok_or_else(|| format!("Timestamp SRT tidak valid: {value}"))?
        .parse::<u64>()
        .map_err(|_| format!("Timestamp SRT tidak valid: {value}"))?;
    let minutes = clock_parts
        .next()
        .ok_or_else(|| format!("Timestamp SRT tidak valid: {value}"))?
        .parse::<u64>()
        .map_err(|_| format!("Timestamp SRT tidak valid: {value}"))?;
    let seconds = clock_parts
        .next()
        .ok_or_else(|| format!("Timestamp SRT tidak valid: {value}"))?
        .parse::<u64>()
        .map_err(|_| format!("Timestamp SRT tidak valid: {value}"))?;
    if clock_parts.next().is_some() || minutes > 59 || seconds > 59 {
        return Err(format!("Timestamp SRT di luar rentang: {value}"));
    }
    let millis = millis
        .parse::<u64>()
        .map_err(|_| format!("Timestamp SRT tidak valid: {value}"))?;
    Ok(hours * 3_600_000 + minutes * 60_000 + seconds * 1_000 + millis)
}

fn format_timestamp(total_ms: u64) -> String {
    let hours = total_ms / 3_600_000;
    let minutes = (total_ms / 60_000) % 60;
    let seconds = (total_ms / 1_000) % 60;
    let millis = total_ms % 1_000;
    format!("{hours:02}:{minutes:02}:{seconds:02},{millis:03}")
}

fn parse_cues(input: &str, offset_ms: u64) -> Result<Vec<Cue>, String> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks = Vec::<Vec<&str>>::new();
    let mut current = Vec::new();
    for line in normalized.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }

    let mut cues = Vec::with_capacity(blocks.len());
    for (block_index, block) in blocks.into_iter().enumerate() {
        let timing_index = if block.first().is_some_and(|line| line.contains("-->")) {
            0
        } else if block.get(1).is_some_and(|line| line.contains("-->")) {
            1
        } else {
            return Err(format!(
                "Baris waktu pada subtitle {} tidak ditemukan.",
                block_index + 1
            ));
        };
        let (start, end) = block[timing_index]
            .split_once("-->")
            .ok_or_else(|| format!("Baris waktu pada subtitle {} tidak valid.", block_index + 1))?;
        let start_ms = parse_timestamp(start)?
            .checked_add(offset_ms)
            .ok_or_else(|| "Timestamp subtitle melebihi batas.".to_string())?;
        let end_ms = parse_timestamp(end)?
            .checked_add(offset_ms)
            .ok_or_else(|| "Timestamp subtitle melebihi batas.".to_string())?;
        if end_ms < start_ms {
            return Err(format!(
                "Waktu selesai subtitle {} lebih awal daripada waktu mulai.",
                block_index + 1
            ));
        }
        let text = block[timing_index + 1..].join("\n");
        cues.push(Cue {
            start_ms,
            end_ms,
            text,
        });
    }
    Ok(cues)
}

const TURBOSCRIBE_WATERMARK: [&str; 9] = [
    "Transcribed",
    "by",
    "TurboScribe.",
    "Go",
    "Unlimited",
    "to",
    "remove",
    "this",
    "message.",
];

fn consume_whitespace(input: &str, mut position: usize) -> Option<usize> {
    let start = position;
    while let Some(character) = input.get(position..)?.chars().next() {
        if !character.is_whitespace() {
            break;
        }
        position += character.len_utf8();
    }
    (position > start).then_some(position)
}

fn watermark_ending(input: &str, start: usize) -> Option<usize> {
    let mut position = start;
    for (index, word) in TURBOSCRIBE_WATERMARK.iter().enumerate() {
        let end = position.checked_add(word.len())?;
        if !input.get(position..end)?.eq_ignore_ascii_case(word) {
            return None;
        }
        position = end;
        if index + 1 < TURBOSCRIBE_WATERMARK.len() {
            position = consume_whitespace(input, position)?;
        }
    }
    Some(position)
}

fn find_watermark(input: &str, search_from: usize) -> Option<(usize, usize)> {
    for (start, _) in input
        .char_indices()
        .filter(|(index, _)| *index >= search_from)
    {
        if start > 0 {
            let previous = input[..start].chars().next_back()?;
            if previous.is_alphanumeric() || previous == '_' {
                continue;
            }
        }
        if let Some(end) = watermark_ending(input, start) {
            return Some((start, end));
        }
    }
    None
}

fn remove_watermarks(text: &str) -> (String, usize) {
    let mut cleaned = String::with_capacity(text.len());
    let mut cursor = 0;
    let mut search_from = 0;
    let mut count = 0;
    while let Some((start, end)) = find_watermark(text, search_from) {
        cleaned.push_str(&text[cursor..start]);
        cursor = end;
        search_from = end;
        count += 1;
    }
    cleaned.push_str(&text[cursor..]);
    if count == 0 {
        return (cleaned, 0);
    }
    let lines = cleaned
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    (lines.join("\n"), count)
}

pub(crate) fn merge_parts(
    parts: &[(u32, u64, String)],
    remove_turboscribe_watermark: bool,
) -> Result<MergedSrt, String> {
    let mut sorted = parts.to_vec();
    sorted.sort_by_key(|(part_number, _, _)| *part_number);

    let mut merged = String::new();
    let mut subtitle_number = 1usize;
    let mut watermark_count = 0usize;
    for (_, offset_ms, content) in sorted {
        for mut cue in parse_cues(&content, offset_ms)? {
            if remove_turboscribe_watermark {
                let (cleaned, removed) = remove_watermarks(&cue.text);
                cue.text = cleaned;
                watermark_count += removed;
                if cue.text.trim().is_empty() {
                    continue;
                }
            }
            merged.push_str(&subtitle_number.to_string());
            merged.push_str("\r\n");
            merged.push_str(&format_timestamp(cue.start_ms));
            merged.push_str(" --> ");
            merged.push_str(&format_timestamp(cue.end_ms));
            merged.push_str("\r\n");
            merged.push_str(&cue.text);
            merged.push_str("\r\n\r\n");
            subtitle_number += 1;
        }
    }
    if merged.is_empty() {
        return Err("Tidak ada subtitle untuk digabungkan.".into());
    }
    Ok(MergedSrt {
        content: merged,
        watermark_count,
    })
}

pub(crate) fn part_number_from_path(path: &str) -> Result<u32, String> {
    let file_name = std::path::Path::new(path)
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
        .to_ascii_lowercase();
    let bytes = file_name.as_bytes();
    let mut search_from = 0;
    while let Some(relative) = file_name[search_from..].find("part") {
        let mut index = search_from + relative + 4;
        while index < bytes.len() && matches!(bytes[index], b'_' | b'-' | b' ') {
            index += 1;
        }
        let number_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if number_start < index {
            return file_name[number_start..index]
                .parse::<u32>()
                .map_err(|_| format!("Nomor part terlalu besar: {path}"));
        }
        search_from += relative + 4;
        if search_from >= bytes.len() {
            break;
        }
    }
    Err(format!(
        "Nomor part tidak ditemukan pada nama file: {path}. Contoh: audio_part2.srt"
    ))
}

#[cfg(test)]
mod tests {
    use super::{merge_parts, part_number_from_path};

    #[test]
    fn offsets_part_two_using_real_previous_part_duration() {
        let merged = merge_parts(
            &[(
                2,
                1_790_000,
                "1\n00:00:05,000 --> 00:00:07,000\nHalo".into(),
            )],
            false,
        )
        .expect("SRT harus berhasil digabungkan");
        assert!(merged.content.contains("00:29:55,000 --> 00:29:57,000"));
    }

    #[test]
    fn accepts_bom_and_crlf_and_renumbers_all_cues() {
        let merged = merge_parts(
            &[
                (
                    10,
                    10_000,
                    "\u{feff}1\r\n00:00:02,005 --> 00:00:03,000\r\nSepuluh".into(),
                ),
                (2, 0, "7\n00:00:01,000 --> 00:00:01,500\nDua".into()),
            ],
            false,
        )
        .expect("SRT harus berhasil digabungkan");
        assert!(
            merged
                .content
                .starts_with("1\r\n00:00:01,000 --> 00:00:01,500\r\nDua")
        );
        assert!(
            merged
                .content
                .contains("2\r\n00:00:12,005 --> 00:00:13,000\r\nSepuluh")
        );
    }

    #[test]
    fn sorts_part_numbers_numerically() {
        assert_eq!(part_number_from_path("clip_part2.srt").unwrap(), 2);
        assert_eq!(part_number_from_path("clip_part10.mp3").unwrap(), 10);
        let merged = merge_parts(
            &[
                (10, 0, "1\n00:00:00,000 --> 00:00:01,000\nTen".into()),
                (2, 0, "1\n00:00:00,000 --> 00:00:01,000\nTwo".into()),
            ],
            false,
        )
        .expect("SRT harus berhasil digabungkan");
        assert!(merged.content.find("Two").unwrap() < merged.content.find("Ten").unwrap());
    }

    #[test]
    fn removes_split_watermark_without_deleting_neighboring_sentence() {
        let merged = merge_parts(
            &[(
                1,
                0,
                "1\n00:00:01,000 --> 00:00:03,000\nKalimat asli. Transcribed by TurboScribe. Go Unlimited to remove this\nmessage.".into(),
            )],
            true,
        )
        .expect("SRT harus berhasil digabungkan");
        assert_eq!(merged.watermark_count, 1);
        assert!(merged.content.contains("Kalimat asli."));
        assert!(!merged.content.contains("TurboScribe"));
        assert!(merged.content.contains("00:00:01,000 --> 00:00:03,000"));
    }

    #[test]
    fn drops_empty_watermark_cues_and_renumbers_remaining_subtitles() {
        let merged = merge_parts(
            &[(
                1,
                0,
                "1\n00:00:01,000 --> 00:00:02,000\nTranscribed by TurboScribe. Go Unlimited to remove this message.\n\n2\n00:00:03,000 --> 00:00:04,000\nKalimat asli.".into(),
            )],
            true,
        )
        .expect("SRT harus berhasil digabungkan");
        assert_eq!(merged.watermark_count, 1);
        assert!(
            merged
                .content
                .starts_with("1\r\n00:00:03,000 --> 00:00:04,000\r\nKalimat asli.")
        );
        assert!(!merged.content.contains("00:00:01,000"));
    }
}
