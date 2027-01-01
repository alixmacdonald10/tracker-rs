# How it works

From the pixels of an image to an orbit on a globe. For how to use the app, see the
[user guide](usage.md).

- [The whole path](#the-whole-path)
- [The parts of the program](#the-parts-of-the-program)
- [1. Read an image](#1-read-an-image)
- [2. Group the images](#2-group-the-images)
- [3. Find the streaks](#3-find-the-streaks)
- [4. Name the object](#4-name-the-object)
- [5. Fit an orbit](#5-fit-an-orbit)
- [6. Three zero points on the sky](#6-three-zero-points-on-the-sky)
- [7. Draw the globe](#7-draw-the-globe)
- [What it gets wrong](#what-it-gets-wrong)
- [Error codes](#error-codes)

Some words first:

- A **FITS file** holds a telescope image and a **header**: a list of named values, one on each
  card.
- An **arcminute** (′) is a sixtieth of a degree. An **arcsecond** (″) is a sixtieth of that.
- A **catalogue** lists the objects in orbit. It gives each orbit as a few numbers, called
  **elements**. A model called **SGP4** turns elements into a position at a given time.

## The whole path

```mermaid
flowchart TD
    F["Folder of FITS files"] --> R["Read header and pixels"]
    R --> G["Group the images<br/>of one object"]
    G --> P["Prepare three pictures:<br/>remove the sky, bring up faint detail"]
    P --> M["Streak model:<br/>boxes in each picture"]
    M --> T["Keep the boxes that<br/>move steadily"]
    T --> L["Fit a line in each image:<br/>the streak"]
    L --> S["Each end of each streak:<br/>a direction at a time"]
    S --> C["Compare with the catalogue"]
    S --> O["Fit a circular orbit"]
    C --> V["Globe"]
    O --> V
```

## The parts of the program

Five Rust crates. An arrow means "uses".

```mermaid
flowchart TD
    A["tracker-app<br/>the window"] --> S["tracker-session<br/>groups images and runs the steps"]
    S --> I["tracker-image<br/>FITS, sky mapping, model, line fit"]
    S --> C["tracker-catalogue<br/>download, save, compare"]
    S --> O["tracker-orbit<br/>time, frames, orbit fit"]
    C --> O
```

The window only draws and takes orders. All the work can run, and be tested, without it.

Slow work runs in the background, so the window stays live:

```mermaid
sequenceDiagram
    actor You
    participant W as Window
    participant B as Background task
    participant D as Disk
    W->>B: Start the app
    B->>D: Read tracker.toml and load the model
    You->>W: Press Analyse
    W->>B: Start
    B->>D: Read tracker.toml and 3 images
    Note over B: Find boxes in the 3 images at the same time
    Note over B: Pick the moving boxes, fit lines
    B->>D: Read the catalogue file of that day
    Note over B: Compare with the catalogue, fit an orbit
    B-->>W: Result
    W-->>You: Marks, candidates and orbits
```

You can start one analysis at a time. Opening another folder drops the results.

## 1. Read an image

Code: [`tracker-image`](../crates/tracker-image/src).

The app needs these header cards:

| For | Cards |
|-----|-------|
| Pixels | `NAXIS` 2, `NAXIS1`, `NAXIS2`, `BITPIX` 16, `BZERO` 32768, `BSCALE` 1 or absent |
| Sky | `CTYPE1`, `CTYPE2`, `CRPIX1`, `CRPIX2`, `CRVAL1`, `CRVAL2`, `CD1_1` to `CD2_2` |
| Site | `OBSLAT`, `OBSLON`, `OBSALT`, or `SITELAT`, `STELONG`, `ELEVATIO` |
| Time | `DATE-OBS` (start, UTC), `EXPTIME` (seconds) |

FITS stores an unsigned 16-bit pixel as a signed number, so the app adds 32768 back.

The sky cards say which point on the sky each pixel looks at. Two forms are read: `TAN`, a flat
view, and `TPV`, a flat view with a correction for the distortion of the optics.

The app refuses a header that other astronomy software could read in another way. A refusal is
better than a position that is wrong with no sign. It refuses:

- `PC` matrices and distortion tables,
- `SIP` or `PV` distortion cards on a `TAN` image,
- a `TPV` image that uses a distortion term above `PV1_10` or `PV2_10`,
- a `TPV` image without `PV1_1` or `PV2_1`,
- angles that are not in degrees, a `LONPOLE` other than 180, or a reference point at or past the
  north pole.

Some images carry the name of the object or its orbit. The app never reads them to find, group or
name anything.

## 2. Group the images

Code: [`group.rs`](../crates/tracker-session/src/group.rs).

The app sorts the images by start time. Then it asks, for each image, whether it follows on from
the last image of a group:

```mermaid
flowchart TD
    A["Next image"] --> B{"Same site?<br/>within 0.01° of latitude<br/>and longitude"}
    B -->|no| N["Does not follow<br/>this group"]
    B -->|yes| C{"Same pointing?<br/>centres no more than half<br/>a field of view apart"}
    C -->|no| N
    C -->|yes| D{"Taken just after?<br/>starts later, pause of<br/>-1 s to 60 s"}
    D -->|no| N
    D -->|yes| J["Follows this group"]
```

- An image that follows several groups joins the one that points nearest to it.
- An image that follows no group starts a new one.
- The pause can be a little below zero because header times are rounded.
- A copy of a file starts at the same time as the original, so it does not join it.

## 3. Find the streaks

Code: [`analyse.rs`](../crates/tracker-session/src/analyse.rs),
[`track.rs`](../crates/tracker-session/src/track.rs),
[`detect.rs`](../crates/tracker-image/src/detect.rs),
[`streak.rs`](../crates/tracker-image/src/streak.rs).

The model says roughly where a streak is. The motion across the three images says which box is
the object. A line fit measures where the streak starts and ends.

### Prepare the picture

1. Estimate the sky brightness: throw out unusually bright or dark pixels several times, then
   take the mean.
2. Subtract it.
3. Stretch what is left so that faint detail shows (an `asinh` curve), as grey values from 0 to
   255.

The window shows this same picture.

### Ask the model

The whole picture is shrunk or grown to fit 640 by 640, with grey bars if it is not square. The
model returns boxes, each with a confidence. By default the app keeps those at 0.3 or more and drops a box that
covers much the same area as a better one.

The model can miss a streak, and it can report boxes that are not one.

The app loads the model when it starts and keeps it in memory. It loads it again only when
`tracker.toml` names another file or the file changes. It reads the three images with the model at
the same time, which takes more memory than one after another, and much less time.

### Keep the boxes that move steadily

A satellite moves in a nearly straight line at a steady speed across a few images. Stars and
faults do not. The app compares positions on the sky, not pixels, so it does not matter if the
telescope moves between images.

It tries each way to take one box, or none, from each image. A way is possible when:

- at least two boxes are taken,
- the boxes lie on one straight, steady path,
- each box is about the size of the line that this speed draws during the exposure, and
- that line is at least 1/160 of the longer side of the image. A shorter one is taken for a
  star.

The way with the most boxes wins, then the most boxes clear of the image edge, then the closest
fit. Only the 20 best boxes of each image are tried.

### Measure each streak

The motion now says where the streak should be in each image, how long and at what angle. The
app fits a blurred line there. This works also in an image where the model found no box.

```mermaid
flowchart TD
    A["Expected place, length and angle<br/>from the motion"] --> B["Fit a blurred line there"]
    B --> C{"Does the line pass<br/>the tests below?"}
    C -->|yes| Y["Streak measured"]
    C -->|no| D["If the longer side is 1,280 pixels<br/>or more, try places beside it"]
    D --> E{"A line there that passes<br/>the same tests, about<br/>as long as expected?"}
    E -->|yes| Y
    E -->|no| Z["Nothing measured<br/>in this image"]
```

The tests:

- Each quarter of the line must stand above the sky, so that a few stars in a row do not pass as
  a line.
- With no box, the line must also stand higher above the sky, and be where the motion says. The
  window calls it **Filled in, not detected**.

After that, an end that is off the image, or very near its edge, is not used. Lines in fewer than
two images mean **no streak found**.

## 4. Name the object

Code: [`identify.rs`](../crates/tracker-session/src/identify.rs),
[`tracker-catalogue`](../crates/tracker-catalogue/src).

### What is compared

A streak starts when the shutter opens and ends when it closes. So each end is a **direction on
the sky at a known time**, seen from a known place.

```mermaid
flowchart LR
    S["One streak"] --> A["First end:<br/>start of the exposure"]
    S --> B["Last end:<br/>end of the exposure"]
    A --> P["Direction + time + telescope site"]
    B --> P
```

For each object in the catalogue file of that day, the app takes the elements nearest in time and
works out where the object would have been seen from the site at those times.

- **Position difference:** the largest angle between a measured end and the prediction.
- **Motion difference:** how far the change of direction differs from the predicted change, as a
  percentage. The change is from the first measured end to the last one. When the first and last
  images both have a measured streak end, that covers speed and direction from the first image
  to the last.

```mermaid
flowchart TD
    A["Each object in the file"] --> B{"Within 1°?"}
    B -->|no| X["Not listed"]
    B -->|yes| C["Candidate"]
    C --> D{"Within the limits?<br/>By default 5′ in position<br/>and 10% in motion"}
    D -->|yes| E["Listed first. The nearest<br/>of these is the match"]
    D -->|no| F["Listed after, nearest first,<br/>up to 5 in all"]
```

Two small effects are left out of the comparison: the shift of the stars due to the motion of the
Earth, and the time that light takes to arrive. Together they are under 1′.

### Where the records come from

```mermaid
sequenceDiagram
    participant A as App
    participant S as space-track.org
    participant D as Catalogue folder
    A->>S: Log in with your user name and password
    S-->>A: Session cookie
    A->>S: Elements from 5 days before to 5 days after
    S-->>A: Three lines for each element set
    A->>D: Save as YYYY-MM-DD.tle
```

The query asks for objects that turn less than four times a day. The app talks to Space-Track
over HTTPS only and follows no redirect. It hides the login in its own debug text, and does not
show a refusal that repeats the password.

## 5. Fit an orbit

Code: [`fit.rs`](../crates/tracker-orbit/src/fit.rs).

The app also works out an orbit from the streaks alone, with no catalogue. It **assumes a
circle**, which leaves four unknowns: the radius, the tilt, which way the orbit is turned, and
where along it the object is. A circle of a given radius has one speed, so the radius sets how
fast the object crosses the sky.

Each streak end gives two numbers (a direction), and the fit needs at least three ends.

```mermaid
flowchart TD
    A["Streak ends: direction, time, site"] --> B["Find each radius with the<br/>right speed, from the first<br/>measured end to the last"]
    B --> C["From each one, adjust the circle until<br/>it misses the ends as little as possible"]
    C --> D{"Average miss<br/>30″ or less?"}
    D -->|no| X["Drop it"]
    D -->|yes| E["Best circle first. Keep another<br/>only if it fits about as well"]
    E --> F["Distance ±, and tilt"]
```

The fit also:

- trusts the end of a streak less **along** the streak (2″) than **across** it (0.5″),
- corrects for the shift of the stars due to the motion of the Earth (about 20″), and
- allows for the time that light takes to arrive.

### How sure is it

The **±** is one standard error of the distance from the telescope. On made-up round orbits,
twice the ± holds the true distance about 95 times in 100, when each end of a streak is off on
its own by the expected amount. It holds it less often when the errors are larger, or when both
ends are off the same way.

The ± grows when the circle misses the ends by more than expected. It covers the error of the
streak ends only. It does **not** cover a stretched orbit, a wrong
clock or a wrong camera. Images taken within a minute or two fix the distance only roughly, and
the ± says how roughly.

## 6. Three zero points on the sky

A position on the sky is a number only when you know where zero is. The app uses three zero
points. Mixing up J2000 and the equinox of the date puts a position about 0.35° out, four times
the match limit.

- **J2000:** the sky as it was in the year 2000. Plate solutions use it.
- **Equinox of the date:** the sky on the day of the images. The angle that the Earth has turned
  counts from it. The Earth's axis wobbles slowly, so in 2027 it is about 0.35° from J2000.
- **TEME:** the frame that SGP4 answers in. It is very close to the equinox of the date.

```mermaid
flowchart LR
    I["Streak ends<br/>J2000"] -->|turn| F["Orbit fit<br/>equinox of the date"]
    K["Catalogue prediction<br/>TEME"] -->|turn| M["Comparison<br/>J2000"]
    I --> M
    F --> G["Globe<br/>equinox of the date"]
    K -->|close enough as it is| G
```

Skip the turn for the telescope site and the site is tens of kilometres from where it was.

## 7. Draw the globe

Code: [`globe.rs`](../crates/tracker-app/src/globe.rs),
[`camera.rs`](../crates/tracker-app/src/camera.rs).

The window library draws flat shapes only, so the app projects each point to the screen itself
and draws lines and dots. The coastlines come from
[Natural Earth](https://www.naturalearthdata.com) and turn with the Earth.
[`tools/coastlines.py`](../tools/coastlines.py) writes the file of them that the app holds. An
orbit is a still ring, and the Earth turns under it.

## What it gets wrong

- The circle assumption gives wrong answers for stretched orbits, and the fit can still look
  good.
- The method is checked only on high orbits.
- A streak that fades out for a quarter of its length, as a tumbling object can, is not measured.
- A long streak is not measured when the motion gets its direction so wrong that the line runs
  more than 10 pixels to the side.
- Only one moving object is found in a group, and only three images of a group are used.
- Satellites that are parked side by side can all be within the limits. The match is the nearest,
  which can be the neighbour.
- Only two styles of site cards are known.
- `TIMESYS`, `RADESYS` and `EQUINOX` are not read. Times are taken as UTC and positions as J2000.
- A FITS header has no size limit. A very large damaged header is read in full, then refused.

## Error codes

Each error has a code that never changes, for use by code and tests. The window shows the
message, not the code.

| Codes | About | Defined in |
|-------|-------|------------|
| 1001 to 1011 | Images and the model | [`tracker-image/src/error.rs`](../crates/tracker-image/src/error.rs) |
| 2001 to 2007 | Folder, settings, analysis | [`tracker-session/src/error.rs`](../crates/tracker-session/src/error.rs) |
| 3001 to 3008 | Catalogue and download | [`tracker-catalogue/src/error.rs`](../crates/tracker-catalogue/src/error.rs) |
