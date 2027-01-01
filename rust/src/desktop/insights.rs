//! The Insights page: how past runs went, by account, model, project and task.
use super::*;
use chrono::{DateTime, Datelike, Days, Local, NaiveDate, TimeDelta, Utc};
use router::outcomes::{self, End, Run, Tally, tally};

const ALL: i64 = 0;
/// More days than this become weeks.
const MOST_DAYS: u64 = 31;
/// The longest list on the page. The rest is added up.
const MOST_ROWS: usize = 8;

/// The saved results, read again only when their file changes.
#[derive(Default)]
pub(super) struct Results {
    pub runs: Vec<Run>,
    stamp: Option<Option<std::time::SystemTime>>,
    days: Option<i64>,
    project: Option<String>,
}

impl Results {
    pub fn read(&mut self, root: &std::path::Path) -> Result<()> {
        let stamp = root.join("outcomes.local.json").metadata().and_then(|m| m.modified()).ok();
        if self.stamp == Some(stamp) {
            return Ok(());
        }
        self.stamp = Some(stamp);
        self.runs = outcomes::load(root)?;
        Ok(())
    }

    /// The verdict on a request: None when it has nothing to rate.
    pub fn verdict(&self, request: &str) -> Option<Option<bool>> {
        self.runs
            .iter()
            .rev()
            .find(|run| run.request == request && !matches!(run.end, End::Limit | End::Canceled))
            .map(|run| run.good)
    }

    fn shown(&self, now: DateTime<Utc>) -> Vec<&Run> {
        let days = self.days.unwrap_or(30);
        self.runs
            .iter()
            .filter(|run| days == ALL || now - run.at < TimeDelta::days(days))
            .filter(|run| self.project.as_ref().is_none_or(|project| run.project == *project))
            .collect()
    }
}

struct Column {
    from: NaiveDate,
    /// Days it covers.
    days: u64,
    tally: Tally,
}

/// One column for each day, or each week over a long time. Quiet days stay.
fn columns(runs: &[&Run]) -> Vec<Column> {
    let day = |run: &Run| run.at.with_timezone(&Local).date_naive();
    let (Some(first), Some(last)) = (runs.iter().map(|r| day(r)).min(), runs.iter().map(|r| day(r)).max()) else {
        return vec![];
    };
    let weekly = (last - first).num_days() as u64 >= MOST_DAYS;
    let days = if weekly { 7 } else { 1 };
    let mut from = if weekly { first - Days::new(first.weekday().num_days_from_monday().into()) } else { first };
    let mut list = vec![];
    while from <= last {
        list.push(Column { from, days, tally: Tally::default() });
        from = from + Days::new(days);
    }
    let start = list[0].from;
    for run in runs {
        list[((day(run) - start).num_days() as u64 / days) as usize].tally.add(run);
    }
    list
}

fn success(tally: &Tally) -> String {
    tally.success().map_or_else(|| "—".into(), |percent| format!("{percent:.0}%"))
}

fn count(n: usize, name: &str) -> String {
    format!("{} {name}{}", grouped(n as i64), if n == 1 { "" } else { "s" })
}

/// Large counts in short form, such as 1.2M.
fn short(n: u64) -> String {
    match n {
        0..=9_999 => grouped(n as i64),
        10_000..=999_949 => format!("{:.0}K", n as f64 / 1e3),
        999_950..=999_949_999 => format!("{:.1}M", n as f64 / 1e6),
        _ => format!("{:.1}B", n as f64 / 1e9),
    }
}

fn details(tally: &Tally) -> String {
    let mut lines = vec![count(tally.runs, "run")];
    if tally.judged > 0 {
        lines.push(format!("{} of {} went well", tally.good, tally.judged));
    }
    if tally.switches > 0 {
        lines.push(count(tally.switches, "limit") + " reached");
    }
    if tally.tokens > 0 {
        lines.push(format!("{} tokens reported", grouped(tally.tokens as i64)));
    }
    lines.join("\n")
}

/// Runs over time as thin columns with one scale.
fn timeline(ui: &mut Ui, list: &[Column]) {
    const HEIGHT: f32 = 118.;
    const BASE: f32 = 20.;
    let most = list.iter().map(|c| c.tally.runs).max().unwrap_or(0).max(1);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, format!("Runs over time, at most {most}")));
    let l = look();
    let paint = ui.painter();
    let label = |at, align, text: String| paint.text(at, align, text, FontId::proportional(11.5), l.dim);
    let scale = label(rect.left_top() + vec2(0., 8.), Align2::LEFT_CENTER, grouped(most as i64));
    let plot = Rect::from_min_max(pos2(scale.right() + 10., rect.top() + 8.), pos2(rect.right(), rect.bottom() - BASE));
    label(pos2(scale.right(), plot.bottom()), Align2::RIGHT_CENTER, "0".into());
    for y in [plot.top(), plot.bottom()] {
        paint.hline(plot.x_range(), y, Stroke::new(1_f32, l.line));
    }
    let step = (plot.width() / list.len() as f32).min(52.);
    let hovered = response
        .hover_pos()
        .filter(|at| at.x >= plot.left())
        .map(|at| ((at.x - plot.left()) / step) as usize)
        .filter(|i| *i < list.len());
    // Dates that would touch are left out.
    let every = (58. / step).ceil().max(1.) as usize;
    for (i, column) in list.iter().enumerate() {
        let left = plot.left() + step * i as f32;
        if hovered == Some(i) {
            paint.rect_filled(Rect::from_x_y_ranges(left..=left + step, plot.y_range()), 0, l.soft);
        }
        let runs = column.tally.runs;
        if runs > 0 {
            let height = (plot.height() * runs as f32 / most as f32).max(2.);
            let width = (step - 2.).clamp(1., 24.);
            let middle = left + step / 2.;
            let bar = Rect::from_x_y_ranges(middle - width / 2.0..=middle + width / 2., plot.bottom() - height..=plot.bottom());
            let top = if width >= 8. && height >= 4. { round(4) } else { 0 };
            paint.rect_filled(bar, CornerRadius { nw: top, ne: top, sw: 0, se: 0 }, l.accent);
        }
        if i % every == 0 {
            // The first date starts at the edge, so it is not cut off.
            let (x, align) = if i == 0 { (plot.left(), Align2::LEFT_CENTER) } else { (left + step / 2., Align2::CENTER_CENTER) };
            if x + 28. <= plot.right() {
                label(pos2(x, rect.bottom() - 6.), align, column.from.format("%b %-d").to_string());
            }
        }
    }
    if let Some(column) = hovered.map(|i| &list[i]) {
        let when = if column.days == 1 {
            column.from.format("%A, %B %-d").to_string()
        } else {
            format!("Week of {}", column.from.format("%B %-d"))
        };
        response.on_hover_text_at_pointer(format!("{when}\n{}", details(&column.tally)));
    }
}

/// One bar for each name, all on the same scale.
fn bars(ui: &mut Ui, mut list: Vec<Tally>) {
    if list.len() > MOST_ROWS {
        let rest = list.split_off(MOST_ROWS - 1);
        let mut other = Tally { name: format!("{} others", rest.len()), ..Default::default() };
        for one in &rest {
            other.runs += one.runs;
            other.good += one.good;
            other.judged += one.judged;
            other.switches += one.switches;
            other.tokens += one.tokens;
        }
        list.push(other);
    }
    let most = list.iter().map(|t| t.runs).max().unwrap_or(1).max(1) as f32;
    let l = look();
    for one in &list {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
        let text = format!("{} · {} good", count(one.runs, "run"), success(one));
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, format!("{}: {text}", one.name)));
        let paint = ui.painter();
        if response.hovered() {
            paint.rect_filled(rect, round(5), l.hover);
        }
        let middle = rect.center().y;
        let names = rect.width() * 0.3;
        let values = 150.;
        paint.with_clip_rect(rect.with_max_x(rect.left() + names - 8.)).text(
            pos2(rect.left() + 4., middle), Align2::LEFT_CENTER, &one.name, FontId::proportional(13.), l.text);
        let track = Rect::from_x_y_ranges(rect.left() + names..=rect.right() - values, middle - 4.0..=middle + 4.);
        let width = (track.width() * one.runs as f32 / most).max(2.);
        let end = if width >= 8. { round(4) } else { 0 };
        paint.rect_filled(track.with_max_x(track.left() + width), CornerRadius { nw: 0, sw: 0, ne: end, se: end }, l.accent);
        paint.text(pos2(rect.right() - 4., middle), Align2::RIGHT_CENTER, text, FontId::proportional(12.), l.dim);
        response.on_hover_text(format!("{}\n{}", one.name, details(one)));
    }
}

/// The last folder of a project.
pub(super) fn short_project(path: &str) -> String {
    match path.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next() {
        None | Some("") => "Default project".into(),
        Some(name) => name.to_owned(),
    }
}

impl App {
    pub(super) fn insights(&mut self, ui: &mut Ui) {
        if !store::keeps_history(&self.b) && self.results.runs.is_empty() {
            small(ui, "Save history is off, so nothing is counted here. Turn it on in History.");
            return;
        }
        let mut projects: Vec<String> = self.results.runs.iter().map(|r| r.project.clone()).collect();
        projects.sort();
        projects.dedup();
        ui.horizontal_wrapped(|ui| {
            let mut days = self.results.days.unwrap_or(30);
            segmented(ui, &mut days, &[(7, "7 days", ""), (30, "30 days", ""), (90, "90 days", ""), (ALL, "All", "Up to the last 2,000 runs.")]);
            self.results.days = Some(days);
            let now = self.results.project.clone();
            combo("insight project").width(190.).selected_text(now.as_deref().map_or("All projects".into(), short_project)).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.results.project, None, "All projects");
                for path in &projects {
                    ui.selectable_value(&mut self.results.project, Some(path.clone()), short_project(path)).on_hover_text(path);
                }
            });
        });
        ui.add_space(4.);
        let shown = self.results.shown(Utc::now());
        if shown.is_empty() {
            small(ui, if self.results.runs.is_empty() {
                "Once routed tasks finish, this page shows how each account and model did."
            } else {
                "No runs in this time. Choose a longer one."
            });
            return;
        }
        let mut all = Tally::default();
        for run in &shown {
            all.add(run);
        }
        let width = tile_width(ui, 165., 4);
        ui.horizontal_wrapped(|ui| {
            tile(ui, width, "Runs", &grouped(all.runs as i64), look().text, None)
                .on_hover_text("Each time a task ran on an account, also when it ran again.");
            tile(ui, width, "Good results", &success(&all), look().text, None).on_hover_text(format!(
                "{} of {} judged runs. Your own verdict counts first, then how the run ended. Limits do not count against a model.",
                all.good, all.judged));
            tile(ui, width, "Limits reached", &grouped(all.switches as i64), look().text, None)
                .on_hover_text("Runs that stopped because the account ran out of quota.");
            let tokens = if all.tokens == 0 { "—".into() } else { short(all.tokens) };
            tile(ui, width, "Tokens reported", &tokens, look().text, None)
                .on_hover_text("Only tokens that the provider reported. Many runs report none.");
        });
        let list = columns(&shown);
        framed(ui, if list.first().is_some_and(|c| c.days == 7) { "runs per week" } else { "runs per day" }, |ui| timeline(ui, &list));
        let each = || shown.iter().copied();
        framed(ui, "accounts", |ui| bars(ui, tally(each(), |r| self.label(&r.account))));
        framed(ui, "models", |ui| bars(ui, tally(each(), |r| model_name(&self.names, &r.model))));
        framed(ui, "projects", |ui| bars(ui, tally(each(), |r| short_project(&r.project))));
        framed(ui, "kinds of task", |ui| bars(ui, tally(each(), |r| r.kind.clone())));
        framed(ui, "what each model does well", |ui| self.strengths(ui, &shown));
        small(ui, "Rate a request in History or its T3 chat. The AI model picker can use these results, a setting in Models.");
    }

    /// Success by model and kind of task, the most used first.
    fn strengths(&self, ui: &mut Ui, shown: &[&Run]) {
        let judged = || shown.iter().copied().filter(|r| r.success().is_some());
        let name = |r: &Run| model_name(&self.names, &r.model);
        let (mut models, mut kinds) = (tally(judged(), name), tally(judged(), |r| r.kind.clone()));
        if models.is_empty() {
            small(ui, "No run here says whether the work was good.");
            return;
        }
        models.truncate(MOST_ROWS);
        kinds.truncate(6);
        Grid::new("strengths").num_columns(kinds.len() + 1).spacing([26., 9.]).min_row_height(18.).show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 18.;
            small(ui, "Model");
            for kind in &kinds {
                small(ui, &kind.name);
            }
            ui.end_row();
            for model in &models {
                ui.label(RichText::new(&model.name).size(13.));
                for kind in &kinds {
                    let mut cell = Tally::default();
                    judged().filter(|r| r.kind == kind.name && name(r) == model.name).for_each(|r| cell.add(r));
                    if cell.judged == 0 {
                        small(ui, "—");
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.;
                        ui.label(RichText::new(success(&cell)).size(13.));
                        small(ui, format!("of {}", cell.judged));
                    })
                    .response
                    .on_hover_text(format!("{}, {}: {} of {} went well", model.name, kind.name, cell.good, cell.judged));
                }
                ui.end_row();
            }
        });
    }

    /// Lets the user say whether a request's result was good.
    pub(super) fn verdict(&mut self, ui: &mut Ui, request: &str) {
        let Some(now) = self.results.verdict(request) else { return };
        for (good, label, hint) in [
            (true, "Good result", "Counts for the models that did this work."),
            (false, "Bad result", "Counts against the models that did this work."),
        ] {
            let on = now == Some(good);
            if ui.selectable_label(on, RichText::new(label).size(12.)).on_hover_text(if on { "Click to take it back." } else { hint }).clicked() {
                match outcomes::rate(&self.db, request, None, (!on).then_some(good)) {
                    Ok(_) => self.info(if on { "Verdict removed" } else { "Verdict saved" }),
                    Err(e) => self.error(e),
                }
                self.results.stamp = None;
                if let Err(e) = self.results.read(&self.db.root) {
                    self.error(e);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(at: &str, end: &str) -> Run {
        serde_json::from_value(json!({"id":at,"request":"r","step":1,"at":at,"kind":"Change","class":"Build",
            "account":"a","model":"m","end":end})).unwrap()
    }

    #[test]
    fn quiet_days_stay_on_the_chart_and_a_long_time_becomes_weeks() {
        let runs = [run("2026-12-01T12:00:00Z", "Done"), run("2026-12-04T12:00:00Z", "Error")];
        let list = columns(&runs.iter().collect::<Vec<_>>());
        assert_eq!(list.iter().map(|c| c.tally.runs).collect::<Vec<_>>(), [1, 0, 0, 1]);
        let runs = [run("2026-10-01T12:00:00Z", "Done"), run("2026-12-04T12:00:00Z", "Done")];
        let list = columns(&runs.iter().collect::<Vec<_>>());
        assert_eq!((list.len(), list[0].days, list.iter().map(|c| c.tally.runs).sum::<usize>()), (10, 7, 2));
        assert!(columns(&[]).is_empty());
    }

    #[test]
    fn a_request_that_only_hit_a_limit_cannot_be_rated() {
        let mut results = Results { runs: vec![run("2026-12-01T12:00:00Z", "Limit")], ..Default::default() };
        assert_eq!(results.verdict("r"), None);
        results.runs.push(run("2026-12-01T13:00:00Z", "Done"));
        assert_eq!(results.verdict("r"), Some(None));
    }

    #[test]
    fn large_counts_are_short() {
        assert_eq!([950, 12_400, 999_999, 2_450_000].map(short), ["950", "12K", "1.0M", "2.5M"]);
    }
}
