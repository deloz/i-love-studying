//! Pure summary view model rendered by the system tray hover card and menu.

use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;

use crate::catalog_view::format_mmss;
use crate::model::{RunStatus, UiSnapshot};
use crate::progress::{format_credit, round_integer, round_one_decimal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayStatusTone {
    Active,
    Paused,
    Completed,
    Idle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraySummary {
    pub status: RunStatus,
    pub tone: TrayStatusTone,
    pub status_label: &'static str,
    pub video_text: String,
    pub progress_text: String,
    pub elapsed_text: String,
    pub percent_text: String,
    pub progress_ratio: Decimal,
    pub total_credit: String,
    pub earned_credit: String,
    pub remaining_credit: String,
    pub learnable_count: String,
}

impl TraySummary {
    /// Convert the exact `0..=1` decimal ratio to `f32` solely for OS/GDI bar rendering.
    #[must_use]
    pub fn progress_ratio_f32(&self) -> f32 {
        self.progress_ratio
            .clamp(Decimal::ZERO, Decimal::ONE)
            .to_f32()
            .unwrap_or(0.0)
    }

    #[must_use]
    pub fn from_snapshot(snapshot: &UiSnapshot) -> Self {
        let run = &snapshot.run;
        let status = run.status();
        let (status_label, tone) = match status {
            RunStatus::Idle => ("未开始", TrayStatusTone::Idle),
            RunStatus::Running => ("运行中", TrayStatusTone::Active),
            RunStatus::Paused => ("已暂停", TrayStatusTone::Paused),
            RunStatus::Completed if run.watching_new_courses => {
                ("巡检待命", TrayStatusTone::Completed)
            }
            RunStatus::Completed => ("已完成", TrayStatusTone::Completed),
        };

        let titles = join_titles(&run.course_title, &run.courseware_title);
        let message = run.message.trim();
        let video_text = match titles {
            Some(text) => text,
            None => match status {
                RunStatus::Idle if message.is_empty() => "尚未开始自动学习".to_string(),
                RunStatus::Completed
                    if run.watching_new_courses
                        && (message.is_empty()
                            || message == "所有可自动播放课件已完成"
                            || message == "没有可自动播放的未完成课件") =>
                {
                    "已学完，正在自动巡检新课程".to_string()
                }
                RunStatus::Completed if message.is_empty() => "所有可播放课件已完成".to_string(),
                _ if message.is_empty() => "等待学习任务".to_string(),
                _ => message.to_string(),
            },
        };

        let current = run.video_time.max(Decimal::ZERO);
        let duration = run.video_duration.max(Decimal::ZERO);
        let has_video_times = duration >= Decimal::ONE || current >= Decimal::new(5, 2);
        let (progress_text, percent_text, progress_ratio) = if has_video_times {
            let percent = run
                .percent
                .or_else(|| {
                    (duration > Decimal::ZERO).then(|| current * Decimal::ONE_HUNDRED / duration)
                })
                .unwrap_or(Decimal::ZERO)
                .clamp(Decimal::ZERO, Decimal::ONE_HUNDRED);
            let duration_text = if duration > Decimal::ZERO {
                format_mmss(duration)
            } else {
                "--:--".to_string()
            };
            (
                format!("{} / {}", format_mmss(current), duration_text),
                format!("{}%", round_integer(percent)),
                percent / Decimal::ONE_HUNDRED,
            )
        } else {
            let (text, percent, ratio) = match status {
                RunStatus::Paused => ("已暂停", "--".to_string(), Decimal::ZERO),
                RunStatus::Completed => ("已完成", "100%".to_string(), Decimal::ONE),
                RunStatus::Idle => ("尚未开始", "--".to_string(), Decimal::ZERO),
                RunStatus::Running => ("等待播放器就绪", "--".to_string(), Decimal::ZERO),
            };
            (text.to_string(), percent, ratio)
        };

        let earned = earned_credit_sum(snapshot);
        let remaining = if snapshot.remaining_credit > Decimal::ZERO {
            snapshot.remaining_credit
        } else {
            snapshot.catalog_obtainable_credit.max(Decimal::ZERO)
        };
        let elapsed_text = if has_video_times {
            format!("已用 {}", format_mmss(current))
        } else if status == RunStatus::Paused {
            "已暂停".to_string()
        } else {
            "等待播放".to_string()
        };
        let learnable_count = if snapshot.learnable_count > 0 {
            snapshot.learnable_count
        } else {
            snapshot.catalog_learnable_count
        };

        Self {
            status,
            tone,
            status_label,
            video_text,
            progress_text,
            elapsed_text,
            percent_text,
            progress_ratio,
            total_credit: format_credit(snapshot.total_credit.max(Decimal::ZERO)),
            earned_credit: format_credit(earned.max(Decimal::ZERO)),
            remaining_credit: format_credit(remaining.max(Decimal::ZERO)),
            learnable_count: learnable_count.to_string(),
        }
    }

    #[must_use]
    pub fn paint_key(&self) -> (u64, u64, u64) {
        let mut ratio_hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in self.progress_ratio.normalize().serialize() {
            ratio_hash ^= u64::from(byte);
            ratio_hash = ratio_hash.wrapping_mul(0x0100_0000_01b3);
        }
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in self
            .status_label
            .bytes()
            .chain(self.percent_text.bytes())
            .chain(self.video_text.bytes())
            .chain(self.progress_text.bytes())
            .chain(self.elapsed_text.bytes())
            .chain(self.total_credit.bytes())
            .chain(self.earned_credit.bytes())
            .chain(self.remaining_credit.bytes())
        {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        (
            ratio_hash,
            hash,
            match self.tone {
                TrayStatusTone::Active => 1,
                TrayStatusTone::Paused => 2,
                TrayStatusTone::Completed => 3,
                TrayStatusTone::Idle => 4,
            },
        )
    }

    #[must_use]
    pub fn plain_text(&self) -> String {
        format!(
            "我爱学习 · {}\n当前视频：{}\n进度：{} · 用了时间 / 总用时：{}\n总得分：{}  已得分：{}  可学学分：{}（{} 门）",
            self.status_label,
            self.video_text,
            self.percent_text,
            self.progress_text,
            self.total_credit,
            self.earned_credit,
            self.remaining_credit,
            self.learnable_count
        )
    }
}

fn join_titles(course_title: &str, courseware_title: &str) -> Option<String> {
    let course = course_title.trim();
    let courseware = courseware_title.trim();
    match (course.is_empty(), courseware.is_empty()) {
        (true, true) => None,
        (false, true) => Some(course.to_string()),
        (true, false) => Some(courseware.to_string()),
        (false, false) => Some(format!("{course} · {courseware}")),
    }
}

fn earned_credit_sum(snapshot: &UiSnapshot) -> Decimal {
    let courses: Decimal = snapshot
        .courses
        .iter()
        .map(|course| course.earned_credit.max(Decimal::ZERO))
        .sum();
    if courses > Decimal::ZERO {
        round_one_decimal(courses)
    } else {
        round_one_decimal(
            snapshot
                .catalog_courses
                .iter()
                .map(|course| course.earned_credit.max(Decimal::ZERO))
                .sum(),
        )
    }
}

#[cfg(test)]
mod tests;
