# The thesis model finds streaks, and its file stays out of the repository

The app exists to show a trained YOLOv7 streak detector at work, so that model finds the streaks and a line fit measures their ends. There is no second finder without a model. The model file stays out of the public repository until the licence of the YOLOv7 code (GPL-3.0) and the permission for the training images are checked.

## Considered options

Removing the stars with the other images of a group, then keeping long thin shapes. It needs no model and worked in a Python prototype, but it does not show the thesis.

## Consequences

A clone of the public repository cannot find streaks.
