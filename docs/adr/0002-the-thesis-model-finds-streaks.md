# The thesis model finds streaks, and its file stays out of the repository

The app exists to show a trained YOLOv7 streak detector at work, so that model finds the streaks and a line fit measures their ends. There is no second finder without a model. The model file stays out of the public repository. Two questions stay open: the permission for the training images, and whether the licence of the YOLOv7 code (GPL-3.0) covers a model that it trained. Answer both before you publish the file.

## Considered options

Removing the stars with the other images of a group, then keeping long thin shapes. It needs no model and worked in a Python prototype, but it does not show the thesis.

## Consequences

A clone of the public repository cannot find streaks.
