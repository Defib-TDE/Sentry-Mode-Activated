/** Labels for the archive clip settings. The keys and stored values stay the same. */

export const ARCHIVE_CLIPS = {
  recent: {
    key: "ARCHIVE_RECENTCLIPS",
    label: "Dashcam buffer (last ~hour)",
    description: "Everything the car records while awake. The car overwrites it after about an hour. Turning this on archives all of it, driving and parked.",
  },
  driving: {
    key: "ARCHIVE_RECENTCLIPS_DRIVING_ONLY",
    label: "Driving only",
    all: "All footage",
    description: "Saves buffer clips where the car left Park, and drops footage recorded while parked the whole time. Cars without driving data keep every clip.",
  },
  saved: {
    key: "ARCHIVE_SAVEDCLIPS",
    label: "Saved clips",
    description: "Clips you saved with the dashcam button, the horn, or voice.",
  },
  sentry: {
    key: "ARCHIVE_SENTRYCLIPS",
    label: "Sentry clips",
    description: "Recorded by Sentry Mode when something triggers it while parked.",
  },
  track: {
    key: "ARCHIVE_TRACKMODECLIPS",
    label: "Track Mode clips",
    description: "Only Performance cars with Track Mode record these. Safe to ignore otherwise.",
  },
} as const
