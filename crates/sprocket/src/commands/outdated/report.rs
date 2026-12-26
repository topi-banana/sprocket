use std::io::Write;

use anyhow::Result;

use super::OutdatedReport;

pub(super) fn print_table(writer: &mut impl Write, report: &OutdatedReport) -> Result<()> {
    if report.dependencies.is_empty() {
        writeln!(writer, "No dependencies found")?;
        return Ok(());
    }
    let mut widths = [
        "Dependency".len(),
        "Current".len(),
        "Latest".len(),
        "Requirement".len(),
        "Manifest".len(),
    ];
    for dependency in &report.dependencies {
        widths[0] = widths[0].max(dependency.name.len());
        widths[1] = widths[1].max(dependency.current.len());
        widths[2] = widths[2].max(dependency.latest.len());
        widths[3] = widths[3].max(dependency.requirement.len());
        widths[4] = widths[4].max(dependency.manifest.len());
    }
    write_row(
        writer,
        ["Dependency", "Current", "Latest", "Requirement", "Manifest"],
        widths,
    )?;
    let dashes: [String; 5] = widths.map(|width| "-".repeat(width));
    write_row(writer, dashes.each_ref().map(String::as_str), widths)?;
    for dependency in &report.dependencies {
        write_row(
            writer,
            [
                dependency.name.as_str(),
                dependency.current.as_str(),
                dependency.latest.as_str(),
                dependency.requirement.as_str(),
                dependency.manifest.as_str(),
            ],
            widths,
        )?;
    }
    Ok(())
}

fn write_row(writer: &mut impl Write, columns: [&str; 5], widths: [usize; 5]) -> Result<()> {
    writeln!(
        writer,
        "{:<width0$}  {:<width1$}  {:<width2$}  {:<width3$}  {:<width4$}",
        columns[0],
        columns[1],
        columns[2],
        columns[3],
        columns[4],
        width0 = widths[0],
        width1 = widths[1],
        width2 = widths[2],
        width3 = widths[3],
        width4 = widths[4],
    )?;
    Ok(())
}
