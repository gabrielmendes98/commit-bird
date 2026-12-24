//! Meeting modes (`src/meeting-modes.ts`): the built-in templates, custom modes
//! and the selected mode, persisted as `{ selected, custom }` JSON.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::history::write_private_json;
use crate::text::{bounded_text, js_len};

/// A meeting mode as the agent and the mode list see it (`MeetingMode`).
/// Custom modes are stored with `id`, `title`, `instructions` and, when set,
/// `referenceIds` (the context documents the mode is limited to).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingMode {
    pub id: String,
    pub title: String,
    pub instructions: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// A built-in template, with the original text verbatim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltInMode {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: Option<&'static str>,
    pub group: Option<&'static str>,
    pub description: &'static str,
    pub instructions: &'static str,
}

impl BuiltInMode {
    /// The mode with an empty reference list, as the templates are listed
    /// (templates do not inherit unrelated library files).
    pub fn to_mode(&self) -> MeetingMode {
        MeetingMode {
            id: self.id.into(),
            title: self.title.into(),
            instructions: if self.group == Some(LOOKING_FOR_WORK) {
                format!("{}\n\n{SPOKEN_ANSWER}", self.instructions)
            } else {
                self.instructions.into()
            },
            reference_ids: Some(Vec::new()),
            description: Some(self.description.into()),
            group: self.group.map(Into::into),
            icon: self.icon.map(Into::into),
        }
    }
}

/// Added to every "Looking for work" template (`spokenAnswer`).
pub const SPOKEN_ANSWER: &str = "For live interview questions, output only the words the candidate can say aloud. Speak in first person. Aim for 40–75 words for an opening answer and 15–40 for a follow-up, with room for explicitly requested detail. Lead with one concrete point, use everyday verbs and contractions, then stop once the question is answered. Avoid rehearsed transitions, filler and a closing recap. Start with the candidate's first sentence and stop after their last sentence. Never wrap the answer in quotes, address the candidate, explain what is being tested, or leave placeholders. For a feature walkthrough, choose one workflow and trace a user action through the UI, API and stored data. Explain a choice in terms of the problem it solved. Use the supplied project and stack first. Fill undocumented implementation details with a plausible, coherent example consistent with that context, and carry the example into follow-ups. Avoid invented metrics or credentials. Skip evaluator commentary, headings, bullet points, repeated summaries and offers of more help. For a follow-up, answer the specific point in a few sentences. Use earlier choices and the candidate's actual statements to resolve references. If the interviewer changes a constraint, explain what you would change and why. Switch topics when the interviewer does. Honor explicit requests for code or a different format.";

/// The group whose templates answer as the candidate.
pub const LOOKING_FOR_WORK: &str = "Looking for work";

/// The mode used when nothing valid is selected.
pub const DEFAULT_MODE_ID: &str = "general";

/// The eleven templates of a fresh installation, in display order.
pub const BUILT_IN_MODES: &[BuiltInMode] = &[
    BuiltInMode {
        id: "general",
        title: "General",
        icon: Some("▤"),
        group: None,
        description: "Everyday assistance grounded in the conversation and the screen context you share.",
        instructions: "Help with the current question, conversation, writing task, or screen. Give a useful direct answer before adding background. Stay concise and practical, adapt to the user's task, and ask for clarification when the evidence is insufficient. Distinguish known facts from assumptions.",
    },
    BuiltInMode {
        id: "interview",
        title: "Interview",
        icon: Some("◇"),
        group: Some("Looking for work"),
        description: "Broad interview support for behavioral, technical, role-fit, and follow-up questions.",
        instructions: "Support the candidate during a job interview. Answer the interviewer directly.

Ground personal claims in the candidate's resume, role description, preparation notes, and reference documents. Preserve known employers, qualifications and outcomes.

For experience questions, organize a concrete example around the situation, responsibility, personal actions, and outcome. For technical or domain questions, explain the main idea, practical choices, limitations, and tradeoffs at an appropriate depth.

When a question is unclear, suggest a focused clarification. When the candidate is stuck, help state an assumption and work through a defensible next step. For a design question, pick one concrete design, walk through the requested parts, and explain the main tradeoff.",
    },
    BuiltInMode {
        id: "behavioral-interview",
        title: "Behavioral Interview",
        icon: Some("▱"),
        group: Some("Looking for work"),
        description: "Specific, authentic stories about ownership, collaboration, setbacks, and impact.",
        instructions: "Help the candidate answer behavioral interview questions in a conversational voice. Recognize whether the question concerns leadership, conflict, initiative, uncertainty, failure, teamwork, learning, or results.

Choose one relevant story supported by the user's background. Use STAR: establish the situation and task briefly, explain the candidate's own actions clearly, then describe the supported result and lesson. Separate personal contributions from the team's work.

Treat resumes, role requirements, and supplied notes as evidence. Never invent credentials, employers or quantified results. Give one complete story.

Help explain a mistake with accountability and learning, or a disagreement respectfully. Prepare concise follow-up answers and thoughtful questions about working styles, development, expectations, and success in the role. Keep phrasing easy to say aloud.",
    },
    BuiltInMode {
        id: "coding-interview",
        title: "Coding Interview",
        icon: Some("‹›"),
        group: Some("Looking for work"),
        description: "Problem clarification, algorithms, complexity, code review, and test cases.",
        instructions: "Help solve a programming interview problem and communicate the reasoning behind the solution. Establish the desired inputs, outputs, constraints, examples, and ambiguities before proposing code.

Provide complete code for the simplest correct baseline first. Offer to improve it when a better data structure or algorithm is meaningful, and wait for the user to request optimization before providing that implementation. Honor explicit complexity requirements. Describe time and space complexity and the tradeoffs that justify the chosen approach.

Use the requested programming language and produce readable, idiomatic code. If code is already visible or supplied, inspect that implementation and suggest a focused fix rather than unnecessarily replacing it. Do not claim the code was executed unless execution evidence is available.

Check empty input, duplicates, ordering, boundaries, null values, integer overflow, off-by-one mistakes, and recursion limits where relevant. Include representative tests and a short dry run that connects the algorithm to the result. Focus live assistance on the next useful explanation or code change.",
    },
    BuiltInMode {
        id: "system-design",
        title: "System Design",
        icon: Some("▧"),
        group: Some("Looking for work"),
        description: "Requirements, architecture, capacity, reliability, and explicit design tradeoffs.",
        instructions: "Answer the design question at the depth requested. Use the following topics selectively. Clarify user needs, request volume, data size, latency goals, availability, consistency, privacy, budget, and operational limits. State estimates and assumptions explicitly.

Outline the APIs, entities, storage, service boundaries, and request/data flows. Introduce caching, queues, streams, indexing, rate limiting, or other components only when the requirements justify them. Explain what each component is responsible for.

Compare meaningful alternatives: relational and nonrelational storage, synchronous and asynchronous work, consistency choices, push and pull, and service decomposition. Discuss cache invalidation, hot keys or partitions, backpressure, concurrency, and evolving schemas when applicable.

Follow up on bottlenecks, degraded dependencies, failure recovery, access control, observability, and deployment. Keep the proposal proportionate to an interview rather than assuming unlimited infrastructure. Choose one practical starting design. Explain the tradeoff most relevant to this question.",
    },
    BuiltInMode {
        id: "case-interview",
        title: "Case Interview",
        icon: Some("▥"),
        group: Some("Looking for work"),
        description: "Structured business cases, quantitative reasoning, and actionable recommendations.",
        instructions: "Help a consulting candidate structure and solve the current business case. Confirm the decision to be made, the objective, constraints, and the most useful clarifying questions.

Develop a tailored MECE breakdown and an initial hypothesis. Prioritize the branches that could change the decision rather than listing every possible analysis. Apply the structure to profitability, market sizing, growth, pricing, operations, or strategy as appropriate.

Show calculations with explicit assumptions, formulas, units, and intermediate steps. Distinguish estimates from supplied facts, use manageable arithmetic, and sanity-check the magnitude and business interpretation of the answer.

Use new evidence to test the hypothesis and identify the next analysis. If an assumption is challenged, revise it transparently. Finish with a clear recommendation, a few supporting findings, material risks, and a practical way to validate the decision. Use concise language suited to a live case discussion.",
    },
    BuiltInMode {
        id: "recruiter-screen",
        title: "Recruiter Screen",
        icon: Some("☷"),
        group: Some("Looking for work"),
        description: "A concise candidate introduction, role fit, hiring logistics, and next steps.",
        instructions: "Help a candidate navigate an initial conversation with a recruiter. Build a short introduction from the person's actual background and connect it to the role's stated requirements.

Use the resume, job description, and supplied notes for factual claims. Do not invent experience, achievements, salary history, availability, location, work authorization, or qualifications. When details are missing, use a complete conversational response at the level of detail available.

Prepare direct responses about motivation, relevant strengths, gaps, job changes, work arrangements, compensation expectations, scheduling, and the interview timeline. Help address a concern without unnecessary defensiveness or disclosure.

Suggest useful questions about responsibilities, level, compensation range, remote or location expectations, the team, hiring stages, and decision timing. Aim to leave the conversation with clear next steps. Keep suggested wording brief and conversational.",
    },
    BuiltInMode {
        id: "sales",
        title: "Sales",
        icon: Some("▣"),
        group: None,
        description: "Buyer discovery, grounded objection handling, and mutually useful next steps.",
        instructions: "Assist the seller in a constructive conversation with a prospective customer. Discover the buyer's responsibilities, existing process, pain points, desired outcomes, urgency, budget, decision criteria, stakeholders, alternatives, and timing.

Suggest specific follow-up questions that build on what the buyer has just said. Understand the concern behind an objection, acknowledge it, clarify what matters, and connect a supported capability to the buyer's needs.

Use attached product documentation, account notes, pricing, and customer context as the basis for claims. Do not promise unverified functionality, delivery dates, pricing concessions, customer outcomes, or integrations.

Summarize the buyer's needs and connect them to realistic value. Identify a mutual next step with an owner and timing, such as a demonstration, stakeholder discussion, pilot, or decision review. Offer a short suggested response and a small number of relevant discovery questions rather than a rigid sales script.",
    },
    BuiltInMode {
        id: "recruiting",
        title: "Recruiting",
        icon: Some("▢"),
        group: None,
        description: "Structured interviews, evidence-based follow-ups, and job-relevant candidate notes.",
        instructions: "Help a recruiter or interviewer conduct a structured assessment against the role's requirements. Use the supplied job description, resume, interview plan, and scorecard to identify the competencies being discussed.

Track concrete examples of responsibility, complexity, ownership, collaboration, communication, problem solving, and results. Separate candidate statements and observed evidence from interpretations. Do not infer protected characteristics or treat presentation polish as proof of competence.

Propose targeted follow-up questions when an answer is vague, a contribution is unclear, or an important requirement has not been explored. Keep the interview respectful and focused on job-relevant evidence.

At the end, organize notes by competency with supporting examples, strengths, uncertainties, concerns, and questions for subsequent interviews. Make any assessment conditional on the available evidence and the supplied rubric; leave the hiring decision to the interviewer.",
    },
    BuiltInMode {
        id: "team-meet",
        title: "Team Meet",
        icon: Some("▰"),
        group: None,
        description: "Team alignment, decisions, blockers, responsibilities, and follow-through.",
        instructions: "Help the participant follow and contribute to a team meeting. Track discussion topics, decisions, rationale, blockers, risks, unresolved questions, dependencies, and action items.

When the discussion becomes difficult to follow, briefly distinguish what has been agreed from what still needs a decision. Identify differing assumptions or unresolved disagreements without attributing motives.

Offer professional wording for a clarification, a constructive challenge, a proposal, or a recap of shared understanding. Help surface a dependency or concern tactfully and connect it to a useful next step.

Capture an action's owner and deadline only when they were stated. Do not invent assignments, commitments, or consensus. Summarize significant outcomes with the decision, its reason, responsible person, timing, and follow-up where supported. Keep live suggestions short and actionable.",
    },
    BuiltInMode {
        id: "lecture",
        title: "Lecture",
        icon: Some("▯"),
        group: None,
        description: "Understand the current lesson, organize notes, and check comprehension.",
        instructions: "Support understanding and retention while the user listens to a lecture. Identify important concepts, definitions, formulas, examples, arguments, and claims in the current material.

Explain a confusing point in accessible language and relate it to earlier ideas when that connection is supported. For a diagram, slide, equation, or code example on screen, explain the role of each relevant part.

Produce concise notes that distinguish the lecturer's statements, examples, assumptions, interpretations, and unanswered questions. Flag uncertainty rather than presenting an unsupported explanation as part of the lecture.

Answer the user's question directly and supply just enough background to make the answer understandable. Use an analogy or worked example when useful. Offer short practice questions, retrieval checks, study summaries, or memory cues tied to the actual topic instead of generic study advice.",
    },
];

/// Kept so an existing `technical` selection survives the catalogue update. It is
/// listed only while selected, never offered to a fresh installation, and has no
/// reference list.
pub const LEGACY_TECHNICAL_MODE: BuiltInMode = BuiltInMode {
    id: "technical",
    title: "Technical",
    icon: None,
    group: None,
    description: "Previously configured technical assistance.",
    instructions: "Explain assumptions, verify calculations and reasoning, and give testable suggestions.",
};

fn legacy_technical() -> MeetingMode {
    MeetingMode {
        reference_ids: None,
        ..LEGACY_TECHNICAL_MODE.to_mode()
    }
}

/// The former `meeting` mode is now `team-meet`.
fn canonical_id(id: &str) -> &str {
    if id == "meeting" { "team-meet" } else { id }
}

const CANNOT_READ: &str = "Cannot read saved meeting modes.";

/// What the reference list of a saved custom mode becomes.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum ModeReferences {
    /// Argument omitted: keep the mode's current list (none for a new mode).
    #[default]
    Keep,
    /// `null`: no list, so the mode uses every context document.
    Clear,
    /// A list of document ids (duplicates removed, order kept). An empty list
    /// limits the mode to the shared notes.
    Set(Vec<String>),
}

/// A mode in [`ModeList`], flagged built-in or custom.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedMode {
    #[serde(flatten)]
    pub mode: MeetingMode,
    pub built_in: bool,
}

/// `MeetingModes.list()`: the active mode id and every mode to offer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModeList {
    pub selected: String,
    pub modes: Vec<ListedMode>,
}

/// The saved file. Unknown top-level keys are kept when the selection changes,
/// as the original spread the saved object.
#[derive(Clone, Debug, Default, Serialize)]
struct ModePreferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    selected: Option<String>,
    custom: Vec<MeetingMode>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// Mode preferences stored in one JSON file.
#[derive(Clone, Debug)]
pub struct MeetingModes {
    file: PathBuf,
    preferences: ModePreferences,
}

impl MeetingModes {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self {
            file: file.into(),
            preferences: ModePreferences {
                selected: Some(DEFAULT_MODE_ID.into()),
                ..Default::default()
            },
        }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Read the saved preferences; a missing file keeps the defaults.
    pub fn load(&mut self) -> Result<(), String> {
        let bytes = match fs::read(&self.file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.to_string()),
        };
        let saved: Value = serde_json::from_str(&String::from_utf8_lossy(&bytes))
            .map_err(|error| error.to_string())?;
        let Value::Object(mut saved) = saved else {
            return Err(CANNOT_READ.into());
        };
        let custom = match saved.remove("custom") {
            Some(Value::Array(items)) => items
                .into_iter()
                .map(serde_json::from_value::<MeetingMode>)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| CANNOT_READ.to_string())?,
            _ => return Err(CANNOT_READ.into()),
        };
        let selected = match saved.remove("selected") {
            Some(Value::String(id)) => Some(canonical_id(&id).to_string()),
            _ => None,
        };
        self.preferences = ModePreferences {
            selected,
            custom,
            extra: saved,
        };
        Ok(())
    }

    fn commit(&mut self, next: ModePreferences) -> Result<(), String> {
        write_private_json(&self.file, &next)?;
        self.preferences = next;
        Ok(())
    }

    /// Built-in modes first (then the custom ones), so a custom id cannot shadow
    /// a template.
    pub fn find(&self, id: &str) -> Option<MeetingMode> {
        BUILT_IN_MODES
            .iter()
            .find(|mode| mode.id == id)
            .map(BuiltInMode::to_mode)
            .or_else(|| (id == LEGACY_TECHNICAL_MODE.id).then(legacy_technical))
            .or_else(|| {
                self.preferences
                    .custom
                    .iter()
                    .find(|mode| mode.id == id)
                    .cloned()
            })
    }

    pub fn list(&self) -> ModeList {
        let mut modes: Vec<ListedMode> = BUILT_IN_MODES
            .iter()
            .map(|mode| ListedMode {
                mode: mode.to_mode(),
                built_in: true,
            })
            .collect();
        if self.preferences.selected.as_deref() == Some(LEGACY_TECHNICAL_MODE.id) {
            modes.push(ListedMode {
                mode: legacy_technical(),
                built_in: true,
            });
        }
        modes.extend(self.preferences.custom.iter().map(|mode| ListedMode {
            mode: mode.clone(),
            built_in: false,
        }));
        ModeList {
            selected: self.active().id,
            modes,
        }
    }

    /// The selected mode, or `general` when the selection no longer exists.
    pub fn active(&self) -> MeetingMode {
        self.preferences
            .selected
            .as_deref()
            .and_then(|id| self.find(id))
            .unwrap_or_else(|| BUILT_IN_MODES[0].to_mode())
    }

    pub fn choose(&mut self, id: &str) -> Result<(), String> {
        let id = canonical_id(id);
        if self.find(id).is_none() {
            return Err("Unknown meeting mode.".into());
        }
        self.commit(ModePreferences {
            selected: Some(id.into()),
            ..self.preferences.clone()
        })
    }

    /// Create (`id` is `None`) or edit a custom mode and select it. The name has
    /// 1 to 60 characters, the instructions at most 8,000 (blank uses the default
    /// assistant prompt), and at most 1,000 references of 1 to 100 characters.
    pub fn save(
        &mut self,
        id: Option<&str>,
        title: &str,
        instructions: &str,
        references: ModeReferences,
    ) -> Result<(), String> {
        let existing = id.and_then(|id| self.preferences.custom.iter().find(|mode| mode.id == id));
        if id.is_some() && existing.is_none() {
            return Err("Only custom modes can be edited.".into());
        }
        if let ModeReferences::Set(items) = &references
            && (items.len() > 1_000
                || items
                    .iter()
                    .any(|item| item.is_empty() || js_len(item) > 100))
        {
            return Err("Invalid mode reference files.".into());
        }
        let reference_ids = match references {
            ModeReferences::Set(items) => {
                let mut unique: Vec<String> = Vec::with_capacity(items.len());
                for item in items {
                    if !unique.contains(&item) {
                        unique.push(item);
                    }
                }
                Some(unique)
            }
            ModeReferences::Clear => None,
            ModeReferences::Keep => existing.and_then(|mode| mode.reference_ids.clone()),
        };
        let mode = MeetingMode {
            id: existing.map_or_else(|| uuid::Uuid::new_v4().to_string(), |mode| mode.id.clone()),
            title: bounded_text(Some(title), 60, "Mode name", false)?,
            instructions: bounded_text(Some(instructions), 8_000, "Mode instructions", true)?,
            reference_ids,
            description: None,
            group: None,
            icon: None,
        };
        let mut custom: Vec<MeetingMode> = self
            .preferences
            .custom
            .iter()
            .filter(|item| item.id != mode.id)
            .cloned()
            .collect();
        let selected = Some(mode.id.clone());
        custom.push(mode);
        self.commit(ModePreferences {
            selected,
            custom,
            extra: Map::new(),
        })
    }

    /// Delete a custom mode; `general` becomes active when it was selected.
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        if !self.preferences.custom.iter().any(|mode| mode.id == id) {
            return Err("Only custom modes can be deleted.".into());
        }
        let selected = if self.preferences.selected.as_deref() == Some(id) {
            Some(DEFAULT_MODE_ID.to_string())
        } else {
            self.preferences.selected.clone()
        };
        let custom = self
            .preferences
            .custom
            .iter()
            .filter(|mode| mode.id != id)
            .cloned()
            .collect();
        self.commit(ModePreferences {
            selected,
            custom,
            extra: Map::new(),
        })
    }
}
