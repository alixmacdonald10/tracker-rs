# TRACKER

Finds objects in orbit in telescope images, names them and draws their orbits.

## Language

### Observations

**Image**:
One FITS file from a telescope, taken with a long exposure.
_Avoid_: Frame

**Picture**:
The grey version of an **Image**, with the sky removed and faint detail brought up. The window shows it and the model reads it.

**Group**:
One or more **Images** of one object, from one site, with a pause of no more than a minute between one and the next. An analysis needs three.
_Avoid_: Set, sequence

**Box**:
A rectangle that the model reports in one **Image**, where it sees a streak. It can be wrong. The code calls it `Detection`.
_Avoid_: Detection (in the docs and the window)

**Streak**:
The measured line that one object leaves in one **Image**. The motion across the **Group** says where to look, so an **Image** with no **Box** can have a **Streak**.
_Avoid_: Trail, track

### Identification

**Candidate**:
A catalogue object near the **Streaks** of a **Group**, listed as a possible explanation.

**Match**:
The nearest **Candidate** that is within the position and motion limits.

**Unknown object**:
An object that has no **Match**.

### Orbits

**Catalogue orbit**:
The orbit of an object as the catalogue publishes it.
_Avoid_: Real orbit, record

**Header orbit**:
An orbit that some **Images** store, used to point the telescope. It is an answer to check against, never an input.

**Fitted orbit**:
An orbit that this project works out from **Streaks** alone.

**Sample orbit**:
A made-up orbit that the app draws until it has a **Catalogue orbit** or a **Fitted orbit**.
