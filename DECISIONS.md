# Design decisions

| Subject | Decision |
| --- | --- |
| [Ownership](docs/BOUNDARIES.md) | Share rules over typed data. Hosts retain control of the snapshot and game facts. |
| [Coverage](docs/CHECKED.md#coverage) | Distinguish an error, authoring advice and a check without enough evidence. |
| [Asset access](API.md#asset-access) | Keep paths local unless the caller grants a containing library. |
| [Runtime snapshots](API.md#runtime-snapshots) | Bind resolved switch, draw and game facts to the exact input records. |
| [Reports](API.md#report-schema-1) | Preserve source locations and version the result independently of CLI policy. |
