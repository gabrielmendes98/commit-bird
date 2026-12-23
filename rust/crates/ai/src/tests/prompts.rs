//! Sanity checks for the prompt templates and language directive.

use crate::prompts::*;

#[test]
fn prompt_constants_and_language_directive_are_populated() {
    for prompt in [
        CONTEXT_RULES,
        CODING_RESPONSE_RULES,
        SCREENSHOT_PROMPT,
        FULL_SCREENSHOT_PROMPT,
        ASK_PROMPT,
        INTERVIEW_PROMPT,
        ARCHIVE_PROMPT,
        SMART_PROMPT,
        NO_QUESTION_PROMPT,
        NOTES_PROMPT,
        COMBINE_NOTES_PROMPT,
        IMPROVE_SOLUTION_QUESTION,
    ] {
        assert!(!prompt.trim().is_empty());
    }
    assert!(SCREENSHOT_PROMPT.contains("screenshot"));
    assert!(FULL_SCREENSHOT_PROMPT.contains("full-screen screenshot"));
    assert_eq!(
        response_language("English"),
        "\nWrite the response in English unless the user explicitly asks for a different language."
    );
}
