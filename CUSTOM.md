# Local integrations

The signed upstream application does not include these changes. Build the custom branch using the upstream build instructions. Configuration comes from the process environment at launch. Keep it outside Git. Device only mode blocks both integrations.

## Forecast

Set HOVER_WEATHER_PLACE to a US city and state separated by a comma. Set HOVER_WEATHER_LAT and HOVER_WEATHER_LON to its decimal coordinates. Ask “Look up the weather for Example Town, New York through this Saturday” using your configured location. The direct route supports one location, Fahrenheit and up to 14 periods. It sends the coordinates to api.weather.gov. It handles typed requests and matching voice tool requests. A voice provider may rephrase the request or answer without using a tool. Other places keep Hover’s ordinary routing. No Firecrawl key is required for this direct route.

## Local MCP reads

Only configure a server you trust. Set HOVER_READONLY_MCP_URL to http://127.0.0.1:PORT/mcp and HOVER_READONLY_MCP_TOOLS to a comma-separated list of tool names. Type `/mcp lookup {"n":1}` for an allowed tool named lookup. This is a local text command. It does not let a voice model, phone or connected MCP client choose a tool. Never include secrets in arguments. The server can log or forward requests. Read-only annotations are self-reported. Results are untrusted text.

The client supports MCP 2025-11-25 JSON over HTTP with a single tools page, no authentication, no redirects and no streaming. It is independent of Hover's incoming MCP bridge.

## Releases

The origin remote is promptadvisers/hover. The fork remote is ogreen111/hover. Keep main an exact upstream mirror, development for new work, custom for tested changes and upstream-test for release candidates. Run `scripts/check-upstream.sh` with GitHub CLI authenticated and Cargo dependencies cached. Use `--verify` to retest, or `--verify-development` for an unpublished development candidate. The script checks ancestry and builds a temporary archive, without switching your checkout. A conflict or diverged branch requires review. No installation or push is performed by the script. Keep the current signed app and previous bundle until live checks pass.
