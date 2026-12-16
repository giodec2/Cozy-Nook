# Furniture packages

Cozy Nook ships the index and preview images in this directory. The editor downloads geometry from the listed sources when a user chooses **Add package** or **Add piece**.

## Collections and credits

The Scopia collection contains 500 models by Scopia Visual Interfaces Systems, including the 30 bundled with Cozy Nook. The model files and original catalogue icons come from Sweet Home 3D’s Scopia 1.9.3 archive. The selector uses resized JPEG copies of those icons and a Cozy Nook render of the sample apartment. The models and adapted previews retain CC BY 3.0. [Source library](https://www.sweethome3d.com/import-models/) · [Scopia attribution and licence](../scopia/ATTRIBUTION.md)

**Poly Haven · Home & garden** contains 167 CC0 pieces. The package index records each artist, the measured width, depth and height, and the original source files. To find the artist’s page, use the portion of the furniture ID after `haven:` in `https://polyhaven.com/a/<id>`. Cozy Nook rendered the individual previews and room cover from the models in Blender. The cover features the lounge chair by Vibrant Nordic, coffee table by Ulan Cabanilla, wooden side table by James Ray Cock and potted plant by Rico Cilliers. [Poly Haven models](https://polyhaven.com/models) · [Asset licence](https://polyhaven.com/license)

## Contributing a package

Add a collection to [index.json](index.json) and its JPEG previews to [thumbnails.zip](https://github.com/giodec2/Cozy-Nook/blob/main/assets/packages/thumbnails.zip). The Poly Haven entry shows the complete schema. A community collection can use a single HTTPS GLB per piece.

1. Choose a versioned package key and a persistent furniture ID for each piece, such as `studio:oak-chair`. Saved plans reference this ID. Use distinct IDs for different furniture and preserve the ID of an existing piece across compatible revisions.
2. Record the collection name, description, creator, source URL and licence URL. For each item, provide the room, category, creator and dimensions in metres in width, depth, height order. Use the existing room and item-type labels from the index. Use the room `Windows`, `Doors` or `Structure` for models that belong under Build.
3. List the model first in `files`, with its HTTPS URL, filename in `path`, exact byte count and SHA-256 digest. A self-contained GLB needs just that entry. A static glTF can instead declare one binary buffer and its PNG or JPEG textures. The sidecar paths must match their URIs in the glTF. For a multi-file glTF also record the SHA-256 digest of the final assembled GLB in `packed_sha256`. The loader checks this digest on import, offline load and re-export. Single-file GLBs reuse the source digest. Host the files at stable URLs and check the licence permits distribution.
4. Use a JPEG for the cover and each piece. A preview key such as `studio:oak-chair` resolves to `studio/oak-chair.jpg` inside the ZIP. Render a cover from the actual pieces in the pack.
5. Run `cargo test --locked`. The opt-in `cargo test --locked live_package_install_and_offline_restore -- --ignored` also downloads the collections and checks the installed meshes. No online registry service is required.
