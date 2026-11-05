module github.com/arsylk/dex-rs/tools/refmodel

go 1.27.1

require (
	github.com/arsylk/dex-mcp v0.0.0
	github.com/arsylk/dexfile v0.2.1
)

// The dex-mcp engine is not published; it is taken from its checkout.
replace github.com/arsylk/dex-mcp => /opt/github/dex-mcp
