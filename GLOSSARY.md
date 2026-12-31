# TRACKER

Finds objects in orbit in telescope images, names them and draws their orbits.

## Language

### Observations

**Image**:
One FITS file from a telescope, taken with a long exposure.
_Avoid_: Frame, picture

**Group**:
Three or more **Images** of one object, from one site, taken seconds apart.
_Avoid_: Set, sequence

**Detection**:
A box that the model reports in one **Image**. It can be wrong.

**Streak**:
The measured trail that one object leaves in one **Image**. A **Detection** becomes a **Streak** when the trail can be measured and it moves consistently across the **Group**.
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
