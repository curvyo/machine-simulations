//! The names a `Configure` or an `Open` chooses (machine, tool library, material, job) laid into the request, and what a new
//! choice makes void: the job's pads, stock height and library of the old machine.

use machsim_core::Mm;
use machsim_core::job::{JobValues, StockValues};

use crate::files::read_job;
use crate::setup::{Request, Setup};

/// The library the machine in use remembers, when a request names no library: it is "chosen so far" once the machine changes.
fn remembered_before(
    request: &Request,
    [machine, tools]: [&Option<String>; 2],
    job: Option<&str>,
) -> Option<String> {
    (machine.is_some() && tools.is_none() && job.is_none() && request.names.tools.is_none())
        .then(|| Setup::load(request).ok())
        .flatten()
        .filter(|setup| setup.from_memory)
        .and_then(|setup| setup.hello.config.tools)
}

/// A job chosen by name: its file's names replace the explicit ones it gives, and its values are read again from the file.
fn take_job(request: &mut Request, name: &str) -> Result<(), String> {
    let file = read_job(&request.dir, name)?;
    for (given, slot) in [
        (&file.values.machine, &mut request.names.machine),
        (&file.values.tools, &mut request.names.tools),
        (&file.values.material, &mut request.names.material),
    ] {
        if given.is_some() {
            *slot = None;
        }
    }
    request.names.job = Some(name.to_owned());
    request.job = None;
    request.saved = None;
    Ok(())
}

/// Applies the names of a `Configure` to `request`. A job's names replace the explicit ones it gives; the names the
/// message gives win over the job's.
///
/// A new machine, tool library or material changes a job that is read from its file in the same way as an edited
/// one: the job's values are taken from the file first, then the ones the choice makes void are dropped (another
/// machine has other pads, another material another blank).
pub(crate) fn choose(
    request: &mut Request,
    [machine, tools, material]: [&Option<String>; 3],
    job: Option<&str>,
) -> Result<(), String> {
    let remembered_before = remembered_before(request, [machine, tools], job);
    if let Some(name) = job {
        take_job(request, name)?;
    }
    if (machine.is_some() || tools.is_some() || material.is_some())
        && request.job.is_none()
        && request.names.job.is_some()
    {
        request.job = Some(Setup::load(request)?.values);
    }
    let old_top = match (machine, &request.job) {
        (Some(_), Some(values)) if values.stock.is_some() => Some(
            Setup::load(request)
                .ok()
                .and_then(|setup| setup.machine.table().top_z),
        ),
        _ => None,
    };
    for (name, slot) in [
        (machine, &mut request.names.machine),
        (tools, &mut request.names.tools),
        (material, &mut request.names.material),
    ] {
        if name.is_some() {
            slot.clone_from(name);
        }
    }
    if let Some(values) = &mut request.job {
        if machine.is_some() {
            (values.machine, values.plate, values.setter) = (None, None, None);
        }
        if material.is_some() {
            (values.material, values.stock) = (None, None);
        }
        if tools.is_some() {
            values.tools = None;
        }
    }
    if let Some(old_top) = old_top {
        follow_table(request, old_top);
    }
    crate::setup_memory::replaces_so_far(
        request,
        machine.as_deref(),
        tools.as_deref(),
        remembered_before,
    );
    Ok(())
}

/// A job stock that lay on the old machine's table (or whose machine had none) lies on the new machine's table: the job
/// values carry its `top_z`, but it was never positioned in Z (spec mr92 part B). A stock above or below the old table
/// was, so it stays where it is.
fn follow_table(request: &mut Request, old_top: Option<Mm>) {
    let Some(values) = request.job.as_ref() else {
        return;
    };
    let Some(stock) = values.stock else {
        return;
    };
    // The job values store `top_z` resolved; only the job file says whether it was given (and an edit of the height
    // makes it the customer's own).
    let file = request
        .names
        .job
        .as_deref()
        .and_then(|name| read_job(&request.dir, name).ok());
    let given = file.as_ref().is_some_and(|file| {
        file.top_given()
            && file
                .values
                .stock
                .is_some_and(|saved| saved.top_z == stock.top_z)
    });
    // Without a table on the old machine nothing says where the stock lay: a job file that gave `top_z` says it was
    // placed; with no file (SetJob, NewJob, `--stock`) or one that left it out, it never was.
    let ungiven = file.as_ref().is_none_or(|file| !file.top_given());
    let rested = match old_top {
        Some(top) => (stock.top_z.0 - stock.thickness.0 - top.0).abs() <= TABLE_REST_TOLERANCE.0,
        None => ungiven,
    };
    if given || !rested {
        return;
    }
    // The new machine's table: the same job with the stock left to the machine's blank.
    let mut probe = request.clone();
    probe.job = Some(JobValues {
        stock: None,
        ..values.clone()
    });
    let Some(new_top) = Setup::load(&probe)
        .ok()
        .and_then(|setup| setup.machine.table().top_z)
    else {
        return;
    };
    if let Some(values) = &mut request.job {
        values.stock = Some(StockValues {
            top_z: Mm(new_top.0 + stock.thickness.0),
            ..stock
        });
    }
}

/// How far (mm) a stock's bottom may be from the table top to count as resting on it.
const TABLE_REST_TOLERANCE: Mm = Mm(1e-6);
