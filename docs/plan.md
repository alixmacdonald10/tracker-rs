# Plan

Words in **bold** in [GLOSSARY.md](../GLOSSARY.md) mean the same thing here.
Decisions are recorded in [adr/](adr/).

## What version 1 must prove

From 3 images, the app finds the object with the thesis model, names it, and shows our orbit
next to the catalogue orbit.

It is a live demo on a Mac with real images. The public repository shows mock screenshots.
Letting a stranger run it is not a goal.

## Rules for this repository

- No real images, and nothing made from them: no measurements, figures, object names or times.
- Documentation uses mock images only. Everything else uses the real local images.
- No Space-Track downloads, no logins and no model file.
- A blurred or watermarked copy of a real image is still made from it, so it stays out too.

## What the images must have

- Sky coordinates in the FITS header.
- A telescope that follows the stars, so the object leaves a streak.
- One moving object in each group.
- A high orbit.

The app says which one is missing where it can tell. The README lists all four.

## What you do in the app

1. Open a folder. The app reads it and its subfolders, and groups images from the same site,
   pointing the same way, taken seconds apart. It does not follow a linked folder, and lists it
   as not read. Images are in one group when:
   - the sites are within 0.01 degrees of latitude and longitude,
   - the image centres are no more than half the field of view apart, and
   - the pause from the end of one exposure to the start of the next is at most 60 seconds. It can
     be 1 second below zero, because header times are rounded, and
   - the next image starts later than the one before it, so a copy of a file does not join it.
2. Pick a group and press Analyse. It needs at least 3 images. A bigger group uses the first,
   the middle and the last, because a long time span says more about the orbit, and says so.
   You can start one analysis at a time, and look at other groups while it runs. Another folder
   drops the results.
3. See the streaks, the candidates and the globe. Each measured image shows the model's box and
   confidence, and the measured streak. For a match, every image of the group shows where the
   catalogue puts the object. You can hide any of these. A box that does not move with the
   object is not shown.
4. Move the time slider.

When something goes wrong, the app says what:

- **Fewer than 3 images:** Analyse is greyed out.
- **A file that cannot be read:** list it with the reason, and show the rest.
- **Model file missing:** images still show, but there is no analysis.
- **One detection missed:** use the motion of the other two to find where it should be, and fit
  a line there. Mark it "filled in, not detected". With no box, the line must also be where the
  motion says, because stars in a row can look like one. If nothing is there, carry on with 2
  and say so.
- **Fewer than 2 detections, or fewer than 2 streaks:** "no streak found".
- **Several candidates:** list them all.
- **No circle passes near the streaks:** "No orbit fits these streaks", and draw no orbit of ours.
- **No match:** "unknown object", with our orbit only.
- **No catalogue for that date:** offer to download it.
- **A saved catalogue that cannot be used:** say which file, and offer to download it again.
- **A download that fails:** say why, with what Space-Track says about a refusal. It is also
  printed in the terminal, to copy. There is no automatic retry, so press the button again.

## Wireframe

All names and numbers are made up.

```
+----------------------------------------------------------------------------+
| TRACKER  [Open folder]                           Catalogue: 1 Jan 2030  ok |
+--------------+----------------------------+--------------------------------+
| GROUPS       | IMAGE             [1] 2 3  | GLOBE             drag to turn |
|              |            +------+        |                                |
| > group 1    |      .     | ====>| 0.80   |           _..---.._            |
|     3 images |   *        +------+        |        .-'         '-.         |
|   group 2    |                        .   |       /     EARTH     \        |
|     3 images |      .        *            |       \               /        |
|   group 3    |                  .         |        '-.         .-'         |
|     2 images |                            |           ''--...--''          |
|              | [x] model box              |                                |
|   [Analyse]  | [x] measured streak        |                                |
|              | [x] catalogue position     |    -- catalogue    == ours     |
+--------------+----------------------------+--------------------------------+
| CANDIDATES              position  motion  | MOCK-SAT A          3 images   |
| > MOCK-SAT A     #90001   20"      ok     | distance  36,000 km  +/- 80    |
|   MOCK-SAT B     #90002  310"      no     | tilt      10 deg               |
|                                           | our orbit assumes a circle     |
+-------------------------------------------+--------------------------------+
| TIME  [play]   -24h |---------------O-------------| +24h      +1h 00m      |
| Our orbit and the catalogue differ by 0.03 deg at this time.               |
+----------------------------------------------------------------------------+
```

## Method

### Read an image

- Read site, start time and exposure from the header. Use `DATE-OBS` where a header has two
  times. Headers use two styles of site keywords.
- Read 16-bit pixels as unsigned. The old Python code got this wrong.
- Reject a header that the Python reference could read in another way: distortion cards on a
  plain tangent plane, a `TPV` header without `PV1_1` or `PV2_1`, `PC` matrices, distortion
  tables, angles that are not in degrees, or a reference point at or past the north pole.
- Some images store a header orbit. Use it only to check answers. Never use it, or the object
  name, to find, group or identify.

### Find streaks

1. Prepare the picture:
   - Background is the mean after sigma clipping (2 sigma, 5 passes). Subtract it and set
     anything below zero to zero.
   - Scale from 0 to 1, apply an asinh stretch (0.0025) and convert to 8-bit.
   - Fit the whole image into 640 by 640 and keep its shape, with grey around it, as in the
     training of the model. Resize as `cv2.INTER_LINEAR` does.
   - Copy into three channels and divide by 255.
2. Run the model once on the whole image. Keep detections with a confidence of 0.3 or more.
   Do not cut the image into squares.
3. Keep the detections that move steadily across the group: at most one in each image, on a
   straight path on the sky, and each about the size of the streak that this motion draws.
4. Measure each streak by fitting a blurred line. Take its direction and length from the motion,
   not from the box: a box does not say which diagonal the streak follows, and trying both picks
   the wrong one too often when stars are on the way. A line is there only if each quarter of it
   stands above the sky. The two ends are the start and end of the exposure. Drop an end that is
   off the detector. Do not trust a line that ends outside the pixels that the fit read. A box
   is only as exact as the picture that the model reads, so on a large image, when nothing is at
   the expected place of a streak, look beside it as far as a box can be off, and take only a
   line of about the expected length there.

### Match the catalogue

- Get the Space-Track records for the date of the images: the elements from 5 days before to
  5 days after, of each object that turns less than 4 times a day. It logs in with
  `SPACETRACK_USER` and `SPACETRACK_PASSWORD`, then asks with the session cookie, because
  Space-Track refuses a login and a query in one request. Each day is saved in one file, outside
  the repository, and is not asked for again. Nothing downloads on its own, and one download runs
  at a time. It cannot be cancelled, but each of its two requests gives up after 2 minutes.
- Sight each end of each streak that is on its image, at the start and the end of the exposure.
  For each object, take the elements that are nearest in time and predict those directions.
- The position difference is the largest angle of any of them.
- The motion difference is that of the change of direction from the first sighting to the last,
  so it covers speed and direction. It uses the whole group, because the speed from one short
  streak is much less exact than the motion across the group.
- A match is within 5 arcminutes and 10% in motion. A short group with a faint streak measures
  the motion less exactly, and a wrong object differs by much more.
- The list holds up to 5 objects within 1 degree, those within the limits first and then the
  nearest. It holds more when more than 5 are within the limits.
- For a match, draw its catalogue orbit on the globe and mark its position on each image.
- Annual aberration and light travel time are left out. Together they are under 1 arcminute.
- Orbit records in headers can pad the day of year with spaces and leave a sign blank. Clean
  them before `satkit` reads them.

### Fit an orbit

- Assume a circle. Solve for radius, tilt, node and position along the orbit, from each end of
  each streak that is on its image. It needs 3 ends or more.
- Start from each radius at which the first and the last end are as far apart as a circle of
  that radius turns in the time between them. This takes the place of random starts: it finds
  the same circles, and gives the same result on every run.
- A short arc of a low orbit can fit 2 circles. List another circle only when it fits about as
  well as the best one: its sum of squared misses, in expected errors, is at most 9.49 more.
- The end of a streak is much less exact along the streak than across it. Expect 2 arcseconds
  along and 0.5 across, and give each its weight. With one figure for both, the plus or minus
  is too small. The figures were chosen after a run on the local images, so a test on those
  images does not check them.
- A circle that misses the ends by more than 30 arcseconds on average is no orbit.
- Plate-solved positions are relative to the stars. Correct for annual aberration (about
  20 arcseconds) and for light travel time.
- Fit in the frame of the equinox of the date, which `earth_angle` counts from, so that the
  globe draws the orbit as it is. Turn the ends and the site there from J2000
  (`satkit::frametransform::qmod2gcrf`). Without this, the site is about 27 km off.
- Measure the error as the full angle. The opposite direction must count as wrong, or the fit
  finds false orbits seen through the Earth.
- Give the distance from the telescope at the first end, with a plus or minus of one standard
  error. The expected errors count in full, and more when the circle misses by more than they
  allow. On made-up orbits, twice the plus or minus holds the true distance about 95 times in
  100 when each end of a streak is off on its own by the expected amount, and about 92 times
  with errors twice that. With errors that both ends share, it holds it less often.

### Compare and move through time

- Draw the catalogue orbit as a solid line, marked "no error bar", and the fitted orbit as a
  dashed line over it, however far you go. The two can lie on each other, so one solid
  line would hide the other. A ring marks our object round the catalogue dot.
- With both, say how far apart they look from the telescope at the time of the slider. The
  growing gap shows how good the fit is.
- For an unknown object, draw the fitted orbit alone, marked "rough, assumes a circle".
- If the catalogue orbit is stretched (eccentricity above 0.01), still draw ours and warn that it
  assumes a circle. On made-up orbits the typical distance error was 5% at eccentricity 0.2 and
  31% at 0.6, and the fit still looked good.
- GPUI has no 3D. Project the points to 2D and draw lines and dots. Coastlines come from
  Natural Earth (public domain).
- The globe does not turn with the Earth: an orbit is a still ring, and the Earth turns under it.
- Drag turns the globe and scroll zooms. At the least zoom the whole orbit is in view, so the
  Earth is small for a high orbit.
- The time slider goes 24 hours each way from the start of the shown group. Play moves 1 hour of
  orbit time each second and stops at the end. Another group puts the time back to its start.
- Until there is a catalogue orbit or a fitted orbit, the app draws a made-up **sample orbit**
  and says so.
- Run the analysis on GPUI's background executor.

## Settings

A settings file with defaults, and no settings screen. It is `tracker.toml` in the folder that
the app runs from, and it is optional:

- detection confidence (0.3)
- match limits (5 arcminutes, 10%)
- eccentricity that triggers the warning (0.01)
- where the model file is (`../tracker-data/model/thesis-streak.onnx`)

The folder of the catalogue records (`../tracker-data/catalogue`) is a setting too.

## Crates

- `tracker-orbit`: time, coordinates, the orbit fit and its plus or minus. No files, no network.
- `tracker-image`: read FITS images, run the model, measure streaks. Uses no other crate here.
- `tracker-catalogue`: download, cache and match catalogue orbits. Uses orbit.
- `tracker-session`: runs the three in order, so the whole process can be tested without the
  window. Uses all of the above.
- `tracker-app`: the GPUI window only. Uses session.

## Libraries

Add each one when the code first needs it.

These built together on macOS, and their numbers matched a Python reference:

- `gpui` `=0.3.0`
- `gpui_platform` `=0.3.0`, with features `runtime_shaders` (no full Xcode needed) and
  `font-kit` (without it there is no text)
- `gpui-component` `=1.2.0`, which pins the same `gpui`
- `fitsrs` `0.4`, which does not apply the unsigned pixel offset: add 32768 to 16-bit values.
  It panics on some damaged headers, so the reader catches that panic.
- `satkit` `0.26` with no default features, for orbit prediction and coordinate frames

- `tract-onnx` `0.23`, with no default features, runs the model. It is pure Rust and needs no
  library of its own at run time. It replaces the earlier idea of `ort`, which is still a release
  candidate and by default downloads a built library when you compile.
- `nalgebra` for the steps of the line fit and of the orbit fit, and `libm` for `erf`
- `toml` and `serde` for the settings file
- `ureq` for the download, and `secrecy` to keep the login out of debug text

Also in use: `thiserror`, and for tests `rstest`, `proptest` and `serde_json`.

Not yet tried: `tracing`.

Write these ourselves:

- **Pixel to sky conversion.** The images use two projections, TAN and TPV. No TPV support turned
  up in the `wcs` crate.
- **The orbit fit solver.** It has 4 unknowns. A small solver on `nalgebra` is enough.
- **How far the Earth has turned.** The `satkit` function reads and makes files for a correction
  that the globe cannot show.

The model is the thesis YOLOv7 model, converted to ONNX once. The converted model gives the same
boxes as the original. It is kept outside this repository.

## Tests

- Tests that need images are marked `ignore` and read `TRACKER_IMAGES`. They fail if they find
  no groups.
- A script writes the answers from the Python prototype into the local data folder. A streak
  matches when each end that is on the image is within 10 pixels of the answer.
- Orbit maths tests use made-up positions, because only those have an exact answer.
- Checks: `cargo fmt`, `cargo clippy`, `cargo audit`, `cargo test`.
- CI runs on Linux, because GitHub often has no free macOS runner. Linux builds the window with
  no display support, so the macOS build and the window are checked only on a Mac.

## Build order

Each step builds its own error screens.

1. **CI and reading images.** Done when pixels and sky positions match the Python prototype.
2. **Window: open a folder, group, show images.** Done when every local group appears.
3. **Globe with coastlines, one orbit and the time slider.** Done when you can turn the globe and
   move through time.
4. **Find streaks with the model.** Done when every local group gives 3 streaks and nothing else,
   matching the Python prototype.
5. **Match the catalogue.** Done when the top candidate in every group is the object named in the
   header, and removing that object from the cache gives "unknown object".
6. **Fit the orbit.** Done when the distance is within 100 km of the header orbit, where there is
   one, and on made-up orbits the true distance falls within twice the plus or minus about 95
   times in 100.
7. **Mock images, screenshots and README.** Done when the documentation shows mocks only.

The made-up images are for the README screenshot only. The script that makes them is kept with
the local data, not in this repository. The user guide is [usage.md](usage.md), and
[how-it-works.md](how-it-works.md) explains the method.

The licence check for step 7: this repository holds no YOLOv7 code (GPL-3.0), no model file and
no training image. The README and its screenshot therefore publish none of them. This is our own
reading, not legal advice. The model stays out ([ADR 0002](adr/0002-the-thesis-model-finds-streaks.md)).

## Later

- Read the settings from a file in a standard directory (on macOS
  `~/Library/Application Support/tracker/`), not from the folder that the app runs from.
- A 4th and later images (needs real groups with more than 3).
- A panel of downloads, with a progress bar or a spinner for each. Now a download shows only as
  a line of text and a greyed button.
- An uncertainty cloud.
- Several objects in one image.
- Windows and Linux. The libraries support them, but the window has never run there.
- Load all the images of a group when you choose the group, so that you can move between them
  with no wait. Now each image loads when you first show it. Load the shown image first, and limit
  how many the app holds: a large group of large images can need gigabytes of memory.
- ensure orbits from space track are shown correctly (eliptical / circular)
- sharpen UI
- UI logo
- Check the model is loaded once at start up
- Bundle GEOJSON in the app
- Add a startup splash screen

## Not doing

- The Gauss method. No free orbit can fix the distance from images this close together.
- Removing stars in the app.
- A command-line tool.

## Limits

- The circle assumption gives wrong answers for stretched orbits, and the fit can still look good.
- The method is only checked on high orbits.
- The motion limit was widened after a run on the local images, so the test on those images does
  not check it.
- A streak that fades out for a quarter of its length, as a tumbling object can, is not
  measured.
- A long streak is not measured when the motion gets its direction so wrong that the part on
  the image goes more than 10 pixels to the side.
- Only the 20 best boxes of each image are tried for the motion.
- A FITS header has no size limit. A very large damaged header is read in full and then rejected.
- The reader knows only the two styles of site keywords that the current images use. Other
  telescope software can name them in another way.
- The reader does not read `TIMESYS`, `RADESYS` or `EQUINOX`. It takes times as UTC and
  positions as J2000.
- The plus or minus covers the expected error of the streak ends only, not clock or camera
  errors.
- Three images taken within a minute or two fix the distance only roughly, and less so for
  faint streaks. The plus or minus says how roughly.
- Satellites that are parked side by side can all be within the limits. The match is then the
  nearest, which can be the neighbour, and the app says how many are within the limits.
