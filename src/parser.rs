use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Todo,
    InProgress,
    Done,
}

impl Status {
    fn marker(&self) -> &'static str {
        match self {
            Status::Todo => "[ ]",
            Status::InProgress => "[~]",
            Status::Done => "[x]",
        }
    }
}

fn parse_status_prefix(s: &str) -> Result<(Status, &str), String> {
    if let Some(r) = s.strip_prefix("[x] ") {
        Ok((Status::Done, r))
    } else if let Some(r) = s.strip_prefix("[~] ") {
        Ok((Status::InProgress, r))
    } else if let Some(r) = s.strip_prefix("[ ] ") {
        Ok((Status::Todo, r))
    } else if s.starts_with('[') {
        // Looks like a status marker but isn't a recognized one.
        Err(format!("invalid status marker in: {s}"))
    } else {
        // No status marker at all — default to Todo and consume nothing.
        // Saving the file later normalizes it by adding a `[ ]` marker.
        Ok((Status::Todo, s))
    }
}

// --- Epics ---

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Epic {
    pub number: u32,
    pub status: Status,
    pub title: String,
    pub body: String,
}

#[derive(Debug)]
pub struct ParsedFile {
    pub preamble: String,
    pub epics: Vec<Epic>,
    pub postamble: String,
}

fn parse_epic_header(line: &str) -> Result<(Status, u32, String), String> {
    let rest = line
        .strip_prefix("### ")
        .ok_or_else(|| format!("not an epic header: {line}"))?;

    let (status, rest) = parse_status_prefix(rest)?;

    let rest = rest
        .strip_prefix("Epic ")
        .ok_or_else(|| format!("missing 'Epic ' prefix in: {line}"))?;
    let colon_pos = rest
        .find(": ")
        .ok_or_else(|| format!("missing ': ' separator in: {line}"))?;
    let number: u32 = rest[..colon_pos]
        .parse()
        .map_err(|e| format!("invalid epic number: {e}"))?;
    let title = rest[colon_pos + 2..].to_string();

    Ok((status, number, title))
}

impl ParsedFile {
    pub fn parse(content: &str) -> Result<Self, String> {
        let lines: Vec<&str> = content.lines().collect();
        let trailing_newline = content.ends_with('\n');

        let epic_list_idx = lines
            .iter()
            .position(|l| *l == "## Epic List")
            .ok_or("missing '## Epic List' heading")?;

        let next_h2_idx = lines[epic_list_idx + 1..]
            .iter()
            .position(|l| l.starts_with("## ") && !l.starts_with("### "))
            .map(|i| i + epic_list_idx + 1);

        let section_end = next_h2_idx.unwrap_or(lines.len());

        let epic_starts: Vec<usize> = (epic_list_idx + 1..section_end)
            .filter(|&i| lines[i].starts_with("### "))
            .collect();

        if epic_starts.is_empty() {
            return Err("no epics found in Epic List section".to_string());
        }

        let mut epics = Vec::new();
        for (idx, &start) in epic_starts.iter().enumerate() {
            let end = epic_starts.get(idx + 1).copied().unwrap_or(section_end);

            let (status, number, title) = parse_epic_header(lines[start])?;

            let body = lines[start + 1..end].join("\n").trim_end().to_string();

            epics.push(Epic {
                number,
                status,
                title,
                body,
            });
        }

        let preamble = lines[..epic_starts[0]].join("\n") + "\n";

        let postamble = if section_end < lines.len() {
            let joined = lines[section_end..].join("\n");
            if trailing_newline {
                joined + "\n"
            } else {
                joined
            }
        } else if trailing_newline {
            "\n".to_string()
        } else {
            String::new()
        };

        Ok(ParsedFile {
            preamble,
            epics,
            postamble,
        })
    }

    pub fn render(&self) -> String {
        let mut out = self.preamble.clone();

        for epic in &self.epics {
            out.push_str(&format!(
                "### {} Epic {}: {}\n",
                epic.status.marker(),
                epic.number,
                epic.title,
            ));
            if !epic.body.is_empty() {
                out.push_str(&epic.body);
                out.push('\n');
            }
            out.push('\n');
        }

        out.push_str(&self.postamble);
        out
    }
}

// --- Stories ---

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Story {
    pub epic_number: u32,
    pub story_number: u32,
    pub status: Status,
    pub priority: Option<String>,
    pub title: String,
    pub body: String,
}

fn try_parse_story_header(line: &str) -> Result<(Status, Option<String>, u32, u32, String), String>
{
    let rest = line.strip_prefix("### ").ok_or("not a ### heading")?;
    let (status, rest) = parse_status_prefix(rest)?;

    let (priority, rest) = if let Some(r) = rest.strip_prefix("(P") {
        let end = r.find(") ").ok_or("unclosed priority marker")?;
        (Some(r[..end].to_string()), &r[end + 2..])
    } else {
        (None, rest)
    };

    let rest = rest.strip_prefix("Story ").ok_or("not a Story header")?;
    let dot = rest.find('.').ok_or("missing '.' in story number")?;
    let epic_number: u32 = rest[..dot]
        .parse()
        .map_err(|e| format!("bad epic number: {e}"))?;
    let colon = rest.find(": ").ok_or("missing ': '")?;
    let story_number: u32 = rest[dot + 1..colon]
        .parse()
        .map_err(|e| format!("bad story number: {e}"))?;
    let title = rest[colon + 2..].to_string();

    Ok((status, priority, epic_number, story_number, title))
}

fn render_story_header(story: &Story) -> String {
    let priority = match &story.priority {
        Some(key) => format!("(P{key}) "),
        None => String::new(),
    };
    format!(
        "### {} {}Story {}.{}: {}",
        story.status.marker(),
        priority,
        story.epic_number,
        story.story_number,
        story.title,
    )
}

pub fn parse_stories(content: &str) -> Vec<Story> {
    let lines: Vec<&str> = content.lines().collect();

    let story_starts: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| try_parse_story_header(line).ok().map(|_| i))
        .collect();

    let mut stories = Vec::new();
    for &start in &story_starts {
        let (status, priority, epic_number, story_number, title) =
            try_parse_story_header(lines[start]).unwrap();

        let end = (start + 1..lines.len())
            .find(|&i| lines[i].starts_with("### ") || lines[i].starts_with("## "))
            .unwrap_or(lines.len());

        let body = lines[start + 1..end].join("\n").trim_end().to_string();

        stories.push(Story {
            epic_number,
            story_number,
            status,
            priority,
            title,
            body,
        });
    }

    stories
}

const PRIORITY_YAML_KEY: &str = "prioritizationMechanism";
const PRIORITY_YAML_VALUE: &str = "\
prioritizationMechanism: >-
  (Pkey) markers in story headers control backlog order. Stories with (Pkey) are
  in the Backlog, sorted lexicographically by key; without one they are in the
  Icebox. Keys are base-36 (0-9, a-z). To prioritize a story, add (Pkey) with a
  key that sorts between its neighbors. Do not renumber existing keys.";

pub fn ensure_priority_comment(content: &str) -> String {
    if content.contains(PRIORITY_YAML_KEY) {
        return content.to_string();
    }

    let trailing_newline = content.ends_with('\n');
    let lines: Vec<&str> = content.lines().collect();

    if lines.first() == Some(&"---") {
        if let Some(close) = lines[1..].iter().position(|l| *l == "---") {
            let close = close + 1; // absolute index of closing ---
            let mut result: Vec<&str> = Vec::with_capacity(lines.len() + 4);
            result.extend_from_slice(&lines[..close]);
            for line in PRIORITY_YAML_VALUE.lines() {
                result.push(line);
            }
            result.extend_from_slice(&lines[close..]);
            let mut output = result.join("\n");
            if trailing_newline {
                output.push('\n');
            }
            return output;
        }
    }

    // No frontmatter — wrap in one
    let mut result = String::from("---\n");
    result.push_str(PRIORITY_YAML_VALUE);
    result.push_str("\n---\n");
    result.push_str(content);
    if trailing_newline && !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

pub fn apply_epic_title_sync(content: &str, epics: &[Epic]) -> String {
    let trailing_newline = content.ends_with('\n');
    let lines: Vec<String> = content
        .lines()
        .map(|line| {
            if let Some(rest) = line.strip_prefix("## Epic ") {
                if let Some(colon) = rest.find(": ") {
                    if let Ok(num) = rest[..colon].parse::<u32>() {
                        if let Some(epic) = epics.iter().find(|e| e.number == num) {
                            return format!("## Epic {}: {}", num, epic.title);
                        }
                    }
                }
            }
            line.to_string()
        })
        .collect();

    let mut output = lines.join("\n");
    if trailing_newline {
        output.push('\n');
    }
    output
}

pub fn apply_story_deletions(content: &str, deletions: &[(u32, u32)]) -> String {
    if deletions.is_empty() {
        return content.to_string();
    }

    let trailing_newline = content.ends_with('\n');
    let lines: Vec<&str> = content.lines().collect();
    let mut result: Vec<&str> = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        if let Ok((_, _, epic_num, story_num, _)) = try_parse_story_header(lines[i]) {
            let end = (i + 1..lines.len())
                .find(|&j| lines[j].starts_with("### ") || lines[j].starts_with("## "))
                .unwrap_or(lines.len());

            if deletions.contains(&(epic_num, story_num)) {
                i = end;
            } else {
                for j in i..end {
                    result.push(lines[j]);
                }
                i = end;
            }
        } else {
            result.push(lines[i]);
            i += 1;
        }
    }

    let mut output = result.join("\n");
    if trailing_newline {
        output.push('\n');
    }
    output
}

pub fn apply_story_updates(content: &str, stories: &[Story]) -> String {
    let trailing_newline = content.ends_with('\n');
    let lines: Vec<&str> = content.lines().collect();
    let mut result: Vec<String> = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        if let Ok((_, _, epic_num, story_num, _)) = try_parse_story_header(lines[i]) {
            let end = (i + 1..lines.len())
                .find(|&j| lines[j].starts_with("### ") || lines[j].starts_with("## "))
                .unwrap_or(lines.len());

            let trailing_blanks = (i + 1..end)
                .rev()
                .take_while(|&j| lines[j].is_empty())
                .count();

            if let Some(updated) = stories
                .iter()
                .find(|s| s.epic_number == epic_num && s.story_number == story_num)
            {
                result.push(render_story_header(updated));
                for body_line in updated.body.lines() {
                    result.push(body_line.to_string());
                }
                for _ in 0..trailing_blanks {
                    result.push(String::new());
                }
            } else {
                for j in i..end {
                    result.push(lines[j].to_string());
                }
            }
            i = end;
        } else {
            result.push(lines[i].to_string());
            i += 1;
        }
    }

    let mut output = result.join("\n");
    if trailing_newline {
        output.push('\n');
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- Epic tests ---

    const SIMPLE_FIXTURE: &str = "\
# Project

## Overview

Some overview text.

## Epic List

### [~] Epic 1: First Epic
Description of first epic.
**FRs covered:** FR1

### [x] Epic 2: Second Epic
Description of second epic.
**FRs covered:** FR2, FR3

### [ ] Epic 3: Third Epic
Description of third epic.

## Next Section

Some other content.
";

    #[test]
    fn parses_epic_count() {
        let parsed = ParsedFile::parse(SIMPLE_FIXTURE).unwrap();
        assert_eq!(parsed.epics.len(), 3);
    }

    #[test]
    fn parses_epic_statuses() {
        let parsed = ParsedFile::parse(SIMPLE_FIXTURE).unwrap();
        assert_eq!(parsed.epics[0].status, Status::InProgress);
        assert_eq!(parsed.epics[1].status, Status::Done);
        assert_eq!(parsed.epics[2].status, Status::Todo);
    }

    #[test]
    fn parses_epic_numbers_and_titles() {
        let parsed = ParsedFile::parse(SIMPLE_FIXTURE).unwrap();
        assert_eq!(parsed.epics[0].number, 1);
        assert_eq!(parsed.epics[0].title, "First Epic");
        assert_eq!(parsed.epics[1].number, 2);
        assert_eq!(parsed.epics[1].title, "Second Epic");
        assert_eq!(parsed.epics[2].number, 3);
        assert_eq!(parsed.epics[2].title, "Third Epic");
    }

    #[test]
    fn parses_epic_body() {
        let parsed = ParsedFile::parse(SIMPLE_FIXTURE).unwrap();
        assert_eq!(
            parsed.epics[0].body,
            "Description of first epic.\n**FRs covered:** FR1"
        );
    }

    #[test]
    fn roundtrip_preserves_content() {
        let rendered = ParsedFile::parse(SIMPLE_FIXTURE).unwrap().render();
        assert_eq!(rendered, SIMPLE_FIXTURE);
    }

    #[test]
    fn roundtrip_preserves_real_file() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../_bmad-output/planning-artifacts/epics.md"
        );
        let content = std::fs::read_to_string(path).unwrap();
        let rendered = ParsedFile::parse(&content).unwrap().render();
        assert_eq!(rendered, content);
    }

    #[test]
    fn parses_title_with_markdown() {
        let input = "\
## Epic List

### [ ] Epic 6: Payment & Subscriptions *(blocked by LLC)*
Some description.

## End
";
        let parsed = ParsedFile::parse(input).unwrap();
        assert_eq!(
            parsed.epics[0].title,
            "Payment & Subscriptions *(blocked by LLC)*"
        );
    }

    #[test]
    fn rejects_missing_epic_list_heading() {
        let input = "# Just a heading\n\nSome text.\n";
        let err = ParsedFile::parse(input).unwrap_err();
        assert!(err.contains("Epic List"));
    }

    #[test]
    fn reorder_changes_output() {
        let mut parsed = ParsedFile::parse(SIMPLE_FIXTURE).unwrap();
        parsed.epics.swap(0, 2);
        let rendered = parsed.render();
        assert!(rendered.contains("### [ ] Epic 3: Third Epic\n"));
        let re_parsed = ParsedFile::parse(&rendered).unwrap();
        assert_eq!(re_parsed.epics[0].number, 3);
        assert_eq!(re_parsed.epics[2].number, 1);
    }

    #[test]
    fn status_change_roundtrips() {
        let mut parsed = ParsedFile::parse(SIMPLE_FIXTURE).unwrap();
        parsed.epics[2].status = Status::Done;
        let rendered = parsed.render();
        let re_parsed = ParsedFile::parse(&rendered).unwrap();
        assert_eq!(re_parsed.epics[2].status, Status::Done);
    }

    // --- Story tests ---

    const STORY_FIXTURE: &str = "\
## Epic List

### [ ] Epic 1: First
Desc.

### [ ] Epic 2: Second
Desc.

## Launch Sequence

Build order here.

---

## Epic 1: First

Description of epic 1.

### [x] Story 1.1: Do the thing

As a user I want things.

**Acceptance Criteria:**

**Given** something
**Then** result

### [ ] Story 1.2: Do another thing

As a user I want more things.

## Epic 2: Second

### [~] Story 2.1: Third story

Body of story 2.1.
";

    #[test]
    fn parses_stories_from_content() {
        let stories = parse_stories(STORY_FIXTURE);
        assert_eq!(stories.len(), 3);
        assert_eq!(stories[0].epic_number, 1);
        assert_eq!(stories[0].story_number, 1);
        assert_eq!(stories[0].status, Status::Done);
        assert_eq!(stories[0].title, "Do the thing");
        assert_eq!(stories[1].epic_number, 1);
        assert_eq!(stories[1].story_number, 2);
        assert_eq!(stories[1].status, Status::Todo);
        assert_eq!(stories[2].epic_number, 2);
        assert_eq!(stories[2].story_number, 1);
        assert_eq!(stories[2].status, Status::InProgress);
    }

    #[test]
    fn parses_story_body() {
        let stories = parse_stories(STORY_FIXTURE);
        assert!(stories[0].body.contains("As a user I want things."));
        assert!(stories[0].body.contains("**Given** something"));
    }

    #[test]
    fn parses_story_with_priority() {
        let content = "\
## Epic List

### [ ] Epic 1: X
Desc.

---

## Epic 1: X

### [x] (Pn) Story 1.1: Prioritized story

Body.
";
        let stories = parse_stories(content);
        assert_eq!(stories.len(), 1);
        assert_eq!(stories[0].priority, Some("n".to_string()));
        assert_eq!(stories[0].title, "Prioritized story");
    }

    #[test]
    fn parses_story_without_priority() {
        let stories = parse_stories(STORY_FIXTURE);
        assert_eq!(stories[0].priority, None);
    }

    #[test]
    fn story_header_roundtrip_no_priority() {
        let story = Story {
            epic_number: 1,
            story_number: 3,
            status: Status::InProgress,
            priority: None,
            title: "Some title".to_string(),
            body: String::new(),
        };
        let header = render_story_header(&story);
        assert_eq!(header, "### [~] Story 1.3: Some title");
        let (status, priority, en, sn, title) = try_parse_story_header(&header).unwrap();
        assert_eq!(status, Status::InProgress);
        assert_eq!(priority, None);
        assert_eq!(en, 1);
        assert_eq!(sn, 3);
        assert_eq!(title, "Some title");
    }

    #[test]
    fn story_header_roundtrip_with_priority() {
        let story = Story {
            epic_number: 4,
            story_number: 2,
            status: Status::Done,
            priority: Some("a3f".to_string()),
            title: "Has priority".to_string(),
            body: String::new(),
        };
        let header = render_story_header(&story);
        assert_eq!(header, "### [x] (Pa3f) Story 4.2: Has priority");
        let (_, priority, _, _, _) = try_parse_story_header(&header).unwrap();
        assert_eq!(priority, Some("a3f".to_string()));
    }

    #[test]
    fn apply_updates_preserves_unchanged() {
        let stories = parse_stories(STORY_FIXTURE);
        let updated = apply_story_updates(STORY_FIXTURE, &stories);
        assert_eq!(updated, STORY_FIXTURE);
    }

    #[test]
    fn apply_updates_changes_status() {
        let mut stories = parse_stories(STORY_FIXTURE);
        stories[1].status = Status::Done;
        let updated = apply_story_updates(STORY_FIXTURE, &stories);
        assert!(updated.contains("### [x] Story 1.2: Do another thing"));
        assert!(!updated.contains("### [ ] Story 1.2"));
    }

    #[test]
    fn apply_updates_adds_priority() {
        let mut stories = parse_stories(STORY_FIXTURE);
        stories[0].priority = Some("n".to_string());
        let updated = apply_story_updates(STORY_FIXTURE, &stories);
        assert!(updated.contains("### [x] (Pn) Story 1.1: Do the thing"));
    }

    #[test]
    fn apply_updates_preserves_body() {
        let mut stories = parse_stories(STORY_FIXTURE);
        stories[0].status = Status::InProgress;
        let updated = apply_story_updates(STORY_FIXTURE, &stories);
        assert!(updated.contains("As a user I want things."));
        assert!(updated.contains("**Given** something"));
    }

    #[test]
    fn stories_roundtrip_real_file() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../_bmad-output/planning-artifacts/epics.md"
        );
        let content = std::fs::read_to_string(path).unwrap();
        let stories = parse_stories(&content);
        assert!(!stories.is_empty(), "should find stories in real file");
        let updated = apply_story_updates(&content, &stories);
        assert_eq!(updated, content);
    }

    // --- Edge cases: epics ---

    #[test]
    fn parses_epic_list_at_end_of_file() {
        let input = "\
## Epic List

### [ ] Epic 1: Only Epic
Description.
";
        let parsed = ParsedFile::parse(input).unwrap();
        assert_eq!(parsed.epics.len(), 1);
        assert_eq!(parsed.epics[0].title, "Only Epic");
        assert_eq!(parsed.postamble, "\n");
    }

    #[test]
    fn file_without_trailing_newline_gets_one_on_render() {
        let input = "\
## Epic List

### [ ] Epic 1: No Newline
Body text.";
        let parsed = ParsedFile::parse(input).unwrap();
        let rendered = parsed.render();
        assert!(rendered.ends_with('\n'), "render always produces a trailing newline");
        assert!(rendered.contains("Body text."));
    }

    #[test]
    fn epic_with_empty_body() {
        let input = "\
## Epic List

### [ ] Epic 1: Empty Body

### [ ] Epic 2: Has Body
Some text.
";
        let parsed = ParsedFile::parse(input).unwrap();
        assert_eq!(parsed.epics[0].body, "");
        assert_eq!(parsed.epics[1].body, "Some text.");
        let rendered = parsed.render();
        let re_parsed = ParsedFile::parse(&rendered).unwrap();
        assert_eq!(re_parsed.epics[0].body, "");
        assert_eq!(re_parsed.epics[1].body, "Some text.");
    }

    #[test]
    fn rejects_invalid_status_marker() {
        let input = "\
## Epic List

### [?] Epic 1: Bad Status
Desc.
";
        let err = ParsedFile::parse(input).unwrap_err();
        assert!(err.contains("invalid status marker"));
    }

    #[test]
    fn epic_without_status_marker_defaults_to_todo() {
        let input = "\
## Epic List

### Epic 1: Graph-Area Bootstrap Skill, Proven on a Pilot Seed Area
Desc.
";
        let parsed = ParsedFile::parse(input).unwrap();
        assert_eq!(parsed.epics.len(), 1);
        assert_eq!(parsed.epics[0].status, Status::Todo);
        assert_eq!(parsed.epics[0].number, 1);
        assert_eq!(
            parsed.epics[0].title,
            "Graph-Area Bootstrap Skill, Proven on a Pilot Seed Area"
        );
    }

    #[test]
    fn epic_without_marker_gets_normalized_on_render() {
        let input = "\
## Epic List

### Epic 1: No Marker Here
";
        let rendered = ParsedFile::parse(input).unwrap().render();
        assert!(rendered.contains("### [ ] Epic 1: No Marker Here"));
    }

    #[test]
    fn story_without_status_marker_defaults_to_todo() {
        let input = "\
## Epic List

### [ ] Epic 1: E

## Epic 1: E

### Story 1.1: No Marker Story
Body.
";
        let stories = parse_stories(input);
        assert_eq!(stories.len(), 1);
        assert_eq!(stories[0].status, Status::Todo);
        assert_eq!(stories[0].epic_number, 1);
        assert_eq!(stories[0].story_number, 1);
        assert_eq!(stories[0].title, "No Marker Story");
    }

    #[test]
    fn rejects_invalid_epic_number() {
        let input = "\
## Epic List

### [ ] Epic abc: Bad Number
Desc.
";
        let err = ParsedFile::parse(input).unwrap_err();
        assert!(err.contains("invalid epic number"));
    }

    // --- Edge cases: stories ---

    #[test]
    fn parse_stories_returns_empty_for_no_stories() {
        let content = "\
## Epic List

### [ ] Epic 1: Only Epics
No stories here.
";
        let stories = parse_stories(content);
        assert!(stories.is_empty());
    }

    #[test]
    fn story_with_empty_body() {
        let content = "\
## Epic List

### [ ] Epic 1: X
Desc.

## Epic 1: X

### [ ] Story 1.1: No Body
### [ ] Story 1.2: Has Body

Some text.
";
        let stories = parse_stories(content);
        assert_eq!(stories.len(), 2);
        assert_eq!(stories[0].body, "");
        assert_eq!(stories[1].body, "\nSome text.");
    }

    #[test]
    fn apply_updates_removes_priority() {
        let content = "\
## Epic List

### [ ] Epic 1: X
Desc.

## Epic 1: X

### [x] (Pn) Story 1.1: Was Prioritized

Body.
";
        let mut stories = parse_stories(content);
        assert_eq!(stories[0].priority, Some("n".to_string()));
        stories[0].priority = None;
        let updated = apply_story_updates(content, &stories);
        assert!(updated.contains("### [x] Story 1.1: Was Prioritized"));
        assert!(!updated.contains("(Pn)"));
    }

    #[test]
    fn apply_updates_changes_title() {
        let mut stories = parse_stories(STORY_FIXTURE);
        stories[0].title = "Renamed Story".to_string();
        let updated = apply_story_updates(STORY_FIXTURE, &stories);
        assert!(updated.contains("### [x] Story 1.1: Renamed Story"));
        assert!(!updated.contains("Do the thing"));
    }

    #[test]
    fn apply_updates_multiple_stories_at_once() {
        let mut stories = parse_stories(STORY_FIXTURE);
        stories[0].status = Status::Todo;
        stories[0].priority = Some("a".to_string());
        stories[1].status = Status::Done;
        stories[1].priority = Some("b".to_string());
        stories[2].title = "New Title".to_string();
        let updated = apply_story_updates(STORY_FIXTURE, &stories);
        assert!(updated.contains("### [ ] (Pa) Story 1.1: Do the thing"));
        assert!(updated.contains("### [x] (Pb) Story 1.2: Do another thing"));
        assert!(updated.contains("### [~] Story 2.1: New Title"));
    }

    #[test]
    fn apply_updates_ignores_unknown_story() {
        let extra = Story {
            epic_number: 99,
            story_number: 1,
            status: Status::Todo,
            priority: None,
            title: "Ghost".to_string(),
            body: String::new(),
        };
        let mut stories = parse_stories(STORY_FIXTURE);
        stories.push(extra);
        let updated = apply_story_updates(STORY_FIXTURE, &stories);
        assert!(!updated.contains("Ghost"));
        let re_parsed = parse_stories(&updated);
        assert_eq!(re_parsed.len(), 3);
    }

    #[test]
    fn try_parse_rejects_non_heading() {
        assert!(try_parse_story_header("Not a heading").is_err());
    }

    #[test]
    fn try_parse_rejects_epic_heading() {
        assert!(try_parse_story_header("### [x] Epic 1: Not A Story").is_err());
    }

    #[test]
    fn story_with_multi_digit_priority_key() {
        let story = Story {
            epic_number: 1,
            story_number: 1,
            status: Status::Todo,
            priority: Some("a3fz9".to_string()),
            title: "Long key".to_string(),
            body: String::new(),
        };
        let header = render_story_header(&story);
        let (_, priority, _, _, _) = try_parse_story_header(&header).unwrap();
        assert_eq!(priority, Some("a3fz9".to_string()));
    }

    #[test]
    fn apply_updates_preserves_trailing_newline() {
        let with_newline = format!("{}\n", STORY_FIXTURE.trim_end());
        let stories = parse_stories(&with_newline);
        let updated = apply_story_updates(&with_newline, &stories);
        assert!(updated.ends_with('\n'));
    }

    #[test]
    fn apply_updates_preserves_no_trailing_newline() {
        let no_newline = STORY_FIXTURE.trim_end();
        let stories = parse_stories(no_newline);
        let updated = apply_story_updates(no_newline, &stories);
        assert!(!updated.ends_with('\n'));
    }

    // --- Body persistence ---

    #[test]
    fn apply_updates_changes_body() {
        let mut stories = parse_stories(STORY_FIXTURE);
        stories[0].body = "\nUpdated body content.".to_string();
        let updated = apply_story_updates(STORY_FIXTURE, &stories);
        assert!(updated.contains("Updated body content."));
        assert!(!updated.contains("As a user I want things."));
        assert!(!updated.contains("**Given** something"));
    }

    #[test]
    fn apply_updates_body_change_preserves_other_stories() {
        let mut stories = parse_stories(STORY_FIXTURE);
        stories[0].body = "\nNew body.".to_string();
        let updated = apply_story_updates(STORY_FIXTURE, &stories);
        assert!(updated.contains("As a user I want more things."));
        assert!(updated.contains("Body of story 2.1."));
    }

    #[test]
    fn apply_updates_body_change_roundtrips() {
        let mut stories = parse_stories(STORY_FIXTURE);
        stories[0].body = "\nRewritten body.\n\n**New section**".to_string();
        let updated = apply_story_updates(STORY_FIXTURE, &stories);
        let re_parsed = parse_stories(&updated);
        assert_eq!(re_parsed[0].body, "\nRewritten body.\n\n**New section**");
        assert_eq!(re_parsed[1].body, stories[1].body);
        assert_eq!(re_parsed[2].body, stories[2].body);
    }

    #[test]
    fn apply_updates_preserves_non_story_content() {
        let mut stories = parse_stories(STORY_FIXTURE);
        stories[0].body = "\nChanged.".to_string();
        let updated = apply_story_updates(STORY_FIXTURE, &stories);
        assert!(updated.contains("## Launch Sequence"));
        assert!(updated.contains("Build order here."));
        assert!(updated.contains("Description of epic 1."));
    }

    // --- Epic title sync ---

    #[test]
    fn epic_title_sync_updates_section_headers() {
        let content = "\
## Epic 1: Old Title

Description.

### [x] Story 1.1: A Story

Body.

## Epic 2: Another Old Title

More content.
";
        let epics = vec![
            Epic { number: 1, status: Status::Done, title: "New Title".to_string(), body: String::new() },
            Epic { number: 2, status: Status::Todo, title: "Another New Title".to_string(), body: String::new() },
        ];
        let updated = apply_epic_title_sync(content, &epics);
        assert!(updated.contains("## Epic 1: New Title"));
        assert!(updated.contains("## Epic 2: Another New Title"));
        assert!(!updated.contains("Old Title"));
    }

    #[test]
    fn epic_title_sync_preserves_other_content() {
        let content = "\
## Epic 1: Original

Description.

### [x] Story 1.1: A Story

Body.
";
        let epics = vec![
            Epic { number: 1, status: Status::Done, title: "Renamed".to_string(), body: String::new() },
        ];
        let updated = apply_epic_title_sync(content, &epics);
        assert!(updated.contains("Description."));
        assert!(updated.contains("### [x] Story 1.1: A Story"));
        assert!(updated.contains("Body."));
    }

    #[test]
    fn epic_title_sync_ignores_unmatched_sections() {
        let content = "\
## Epic 1: Keep This

## Other Section

Some text.
";
        let epics = vec![
            Epic { number: 2, status: Status::Todo, title: "No Match".to_string(), body: String::new() },
        ];
        let updated = apply_epic_title_sync(content, &epics);
        assert!(updated.contains("## Epic 1: Keep This"));
        assert!(updated.contains("## Other Section"));
    }

    // --- Priority comment ---

    #[test]
    fn ensure_comment_creates_frontmatter_when_missing() {
        let content = "\
# My Project

## Epic 1: First

Body.
";
        let updated = ensure_priority_comment(content);
        assert!(updated.starts_with("---\n"));
        assert!(updated.contains("prioritizationMechanism"));
        assert!(updated.contains("# My Project"));
    }

    #[test]
    fn ensure_comment_inserts_into_existing_frontmatter() {
        let content = "\
---
status: complete
---

# My Project

## Epic 1: First
";
        let updated = ensure_priority_comment(content);
        assert!(updated.contains("prioritizationMechanism"));
        assert!(updated.contains("status: complete"));
        let key_pos = updated.find("prioritizationMechanism").unwrap();
        let close_pos = updated.rfind("---").unwrap();
        assert!(key_pos < close_pos, "key should be inside frontmatter");
        assert!(updated.contains("# My Project"));
    }

    #[test]
    fn ensure_comment_is_idempotent() {
        let content = "\
---
status: complete
---

# Project
";
        let once = ensure_priority_comment(content);
        let twice = ensure_priority_comment(&once);
        assert_eq!(once, twice);
    }

    // --- Story deletion ---

    #[test]
    fn delete_story_removes_entire_block() {
        let content = "\
## Epic 1: First

### [x] Story 1.1: To Delete

Body of deleted story.

### [ ] Story 1.2: To Keep

Body of kept story.
";
        let result = apply_story_deletions(content, &[(1, 1)]);
        assert!(!result.contains("Story 1.1"));
        assert!(!result.contains("Body of deleted story"));
        assert!(result.contains("### [ ] Story 1.2: To Keep"));
        assert!(result.contains("Body of kept story."));
    }

    #[test]
    fn delete_story_preserves_non_story_content() {
        let result = apply_story_deletions(STORY_FIXTURE, &[(1, 1)]);
        assert!(result.contains("## Launch Sequence"));
        assert!(result.contains("Build order here."));
        assert!(result.contains("## Epic 1: First"));
        assert!(result.contains("Description of epic 1."));
    }

    #[test]
    fn delete_story_noop_for_unknown_id() {
        let result = apply_story_deletions(STORY_FIXTURE, &[(99, 1)]);
        assert_eq!(result, STORY_FIXTURE);
    }

    #[test]
    fn delete_story_noop_for_empty_deletions() {
        let result = apply_story_deletions(STORY_FIXTURE, &[]);
        assert_eq!(result, STORY_FIXTURE);
    }

    #[test]
    fn delete_multiple_stories() {
        let result = apply_story_deletions(STORY_FIXTURE, &[(1, 1), (2, 1)]);
        assert!(!result.contains("Story 1.1"));
        assert!(!result.contains("Story 2.1"));
        assert!(result.contains("### [ ] Story 1.2: Do another thing"));
    }

    #[test]
    fn delete_last_story_in_section() {
        let content = "\
## Epic 1: First

### [x] Story 1.1: Only Story

Body.

## Epic 2: Second

More content.
";
        let result = apply_story_deletions(content, &[(1, 1)]);
        assert!(!result.contains("Story 1.1"));
        assert!(result.contains("## Epic 1: First"));
        assert!(result.contains("## Epic 2: Second"));
        assert!(result.contains("More content."));
    }

    #[test]
    fn delete_story_with_priority() {
        let content = "\
## Epic 1: X

### [ ] (Pn) Story 1.1: Prioritized

Body.

### [ ] Story 1.2: Other

Other body.
";
        let result = apply_story_deletions(content, &[(1, 1)]);
        assert!(!result.contains("Prioritized"));
        assert!(result.contains("### [ ] Story 1.2: Other"));
    }

    #[test]
    fn delete_story_roundtrip_with_real_file() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../_bmad-output/planning-artifacts/epics.md"
        );
        let content = std::fs::read_to_string(path).unwrap();
        let stories = parse_stories(&content);
        assert!(stories.len() > 1);
        let first = &stories[0];
        let result = apply_story_deletions(&content, &[(first.epic_number, first.story_number)]);
        let remaining = parse_stories(&result);
        assert_eq!(remaining.len(), stories.len() - 1);
        assert!(!remaining.iter().any(|s|
            s.epic_number == first.epic_number && s.story_number == first.story_number));
    }

    #[test]
    fn ensure_comment_preserves_existing_content() {
        let content = "\
Some preamble.

## Epic 1: First

### [ ] Story 1.1: A Story

Body.
";
        let updated = ensure_priority_comment(content);
        assert!(updated.contains("Some preamble."));
        assert!(updated.contains("### [ ] Story 1.1: A Story"));
        assert!(updated.contains("Body."));
    }
}
