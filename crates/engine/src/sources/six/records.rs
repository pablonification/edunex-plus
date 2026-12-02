//! SIX records as feeds (`six/records.ts`, #78, #79, #80): the transcript with graduation progress, the
//! curriculum with the Student's registrations, the study plan and UKT bills, each read when SIX's session
//! starts and then once a day, each with the rows its pages left out. A record page whose layout changed is
//! said on its own screens (`shows`), not as all of SIX changing.

use super::dates::HOUR;
use super::pages::{SixPages, pages_for, paths};
use super::readers::{bills, common, curriculum, krs, progress, syllabus, transcript};
use crate::errors::{EngineError, ErrorKind};
use crate::sources::skipped::Skipped;
use crate::sources::source::{Datasets, Feed, FeedRead, SourceContext};
use crate::sync::scheduler::Priority;
use edunex_core::models::datasets as ds;
use edunex_core::models::{Curriculum, CurriculumProgram, Syllabus};
use std::sync::{Arc, Weak};

/// Read once a day, after SIX's pages for today, and on a refresh only when the last read is an hour old.
fn daily(
    name: &str,
    shows: &'static [&'static str],
    run: impl Fn(&dyn SourceContext, &dyn SixPages) -> Result<(), EngineError> + Send + Sync + 'static,
    context: &Arc<dyn SourceContext>,
    pages: &Arc<dyn SixPages>,
) -> Feed {
    let weak: Weak<dyn SourceContext> = Arc::downgrade(context);
    let pages = pages.clone();
    let mut feed = Feed::new(
        name,
        24 * HOUR,
        HOUR,
        move |_current, read: Arc<dyn FeedRead>| {
            let Some(context) = weak.upgrade() else {
                return Ok(());
            };
            let context = context.for_read(read.clone());
            let pages = pages_for(&pages, read);
            run(&*context, &*pages)
        },
    );
    feed.priority = Priority::Later;
    feed.refresh_after = Some(HOUR);
    feed.shows = Some(shows);
    feed
}

pub fn register_six_record_feeds(context: &Arc<dyn SourceContext>, pages: &Arc<dyn SixPages>) {
    // Behind today's pages in SIX's line, alongside the public catalog's pages that name the Student's courses.
    let behind = pages.later().unwrap_or_else(|| pages.clone());
    context.feed(daily(
        "six.transcript",
        &["six.transcript", "six.progress"],
        run_transcript,
        context,
        &behind,
    ));
    context.feed(daily(
        "six.curriculum",
        &["six.curriculum"],
        run_curriculum,
        context,
        &behind,
    ));
    context.feed(daily("six.krs", &["six.krs"], run_krs, context, &behind));
    context.feed(daily(
        "six.bills",
        &["six.bills"],
        run_bills,
        context,
        &behind,
    ));
}

pub fn run_transcript(
    context: &dyn SourceContext,
    pages: &dyn SixPages,
) -> Result<(), EngineError> {
    let who = pages.who()?;
    let history = pages.page(&paths::transcript(&who), false)?;
    // SIX shows the IPK on the curriculum-position page; the transcript's rows are checked against it.
    let (from_transcript, from_progress) = (Skipped::new(), Skipped::new());
    let (progress, ipk) =
        progress::read_progress(&pages.page(&paths::progress(&who), false)?, &from_progress)?;
    let transcript = transcript::read_transcript(&history, ipk, &from_transcript)?;
    context.set::<ds::SixTranscript>(&transcript, &from_transcript.rows())?;
    context.set::<ds::SixProgress>(&progress, &from_progress.rows())?;
    Ok(())
}

pub fn run_curriculum(
    context: &dyn SourceContext,
    pages: &dyn SixPages,
) -> Result<(), EngineError> {
    let skipped = Skipped::new();
    let curriculum = fetch_curriculum(pages, &skipped)?;
    context.set::<ds::SixCurriculum>(&curriculum, &skipped.rows())?;
    Ok(())
}

pub fn run_krs(context: &dyn SourceContext, pages: &dyn SixPages) -> Result<(), EngineError> {
    let skipped = Skipped::new();
    let plan = krs::read_krs(&pages.page(&paths::krs(&pages.who()?), false)?, &skipped)?;
    context.set::<ds::SixKrs>(&plan, &skipped.rows())?;
    Ok(())
}

pub fn run_bills(context: &dyn SourceContext, pages: &dyn SixPages) -> Result<(), EngineError> {
    let skipped = Skipped::new();
    let bills = bills::read_bills(&pages.page(&paths::bills(&pages.who()?), false)?, &skipped)?;
    context.set::<ds::SixBills>(&bills, &skipped.rows())?;
    Ok(())
}

/// The curriculum in force for the Student's program, its structure, and what the Student registered for;
/// None when SIX lists none or marks every curriculum it lists ✗ (a first-year program's).
pub fn fetch_curriculum(
    pages: &dyn SixPages,
    skipped: &Skipped,
) -> Result<Option<Curriculum>, EngineError> {
    // fetchCurriculum: one async function below the feed's run.
    let who = pages.who_within(1)?;
    let list =
        curriculum::read_curriculum_list(&pages.page(&paths::curricula(&who), false)?, skipped)?;
    let mut in_force: Vec<&curriculum::CurriculumListEntry> =
        list.iter().filter(|e| e.active == Some(true)).collect();
    in_force.sort_by(|a, b| b.year.total_cmp(&a.year));
    let Some(current) = in_force.first() else {
        if list.iter().all(|e| e.active == Some(false)) {
            return Ok(None);
        }
        // A mark the app couldn't read might be the ✓.
        return Err(common::changed(
            "curriculum list",
            "no curriculum is in force",
        ));
    };
    let structure = curriculum::read_curriculum_structure(
        &pages.page(&current.structure_path, false)?,
        skipped,
    )?;
    let registrations =
        curriculum::read_schemes(&pages.page(&paths::schemes(&who), false)?, skipped)?;
    Ok(Some(Curriculum {
        name: structure.name,
        year: current.year,
        program: CurriculumProgram {
            code: current.code.clone(),
            name: current.program.clone(),
            faculty: current.faculty.clone(),
        },
        graduation_sks: current.graduation_sks,
        semesters: current.semesters,
        required: structure.required,
        specializations: structure.specializations,
        minors: structure.minors,
        catalog: structure.catalog,
        registrations,
    }))
}

/// A course's syllabus, on demand (the Planner, a course page): one page, so no feed reads it.
pub fn fetch_syllabus(pages: &dyn SixPages, course_id: &str) -> Result<Syllabus, EngineError> {
    if course_id.is_empty() || !course_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(EngineError::new(
            ErrorKind::Rejected,
            format!("\"{course_id}\" isn't a SIX course id"),
        ));
    }
    syllabus::read_syllabus(
        &pages.page(&paths::syllabus(&pages.who_within(1)?, course_id), false)?,
        course_id,
    )
}
