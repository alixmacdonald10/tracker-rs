# Real images stay out of the repository

The repository is public, but we have no permission to share the telescope images. No real image, and nothing made from one, enters the repository. Tests read the images from a local folder outside it, and documentation uses mock images only.

## Consequences

- The public build cannot run the tests that need images. Run them on a machine that has the images before you merge.
- A file committed by mistake stays in the git history. Keeping the images outside the repository prevents this.
