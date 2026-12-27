# Local integrations

The signed upstream application does not include these changes. Build the custom branch using the upstream build instructions. Configuration comes from the process environment at launch. Keep it outside Git. Device only mode blocks both integrations.

## Forecast

Set HOVER_WEATHER_PLACE to a US city and state separated by a comma. Set HOVER_WEATHER_LAT and HOVER_WEATHER_LON to its decimal coordinates. This enables direct forecast routing. The configured place takes priority when the location is omitted or matches the configured city.

- “What's the weather tomorrow?”
- “Hourly weather for Portland, Oregon” returns up to six hourly periods.
- “Weather in Chicago on Friday” selects one day.
- “Look up the weather for Example Town, New York through this Saturday” includes Saturday night when available.

Other US places are looked up locally using the [2026 Census National Places Gazetteer](https://www.census.gov/geographies/reference-files/time-series/geo/gazetteer-files.html). Include the state name or postal abbreviation to avoid ambiguous names. If asked to clarify, repeat the complete request with the state. Coordinates represent places, not exact addresses. To reproduce the index, download the national places archive linked in scripts/weather-places.py and run that script from the repository root with the archive path.

The direct route sends coordinates to api.weather.gov for Fahrenheit forecasts of up to 14 daily and nightly periods. It needs no Firecrawl key. Unrecognized wording and locations can follow ordinary research routing. A voice provider can still rephrase a question or answer without calling a tool.

## Local MCP reads

Only configure a server you trust. Set HOVER_READONLY_MCP_URL to http://127.0.0.1:PORT/mcp and HOVER_READONLY_MCP_TOOLS to a comma-separated list of tool names. Type `/mcp lookup {"n":1}` for an allowed tool named lookup. This is a local text command. It does not let a voice model, phone or connected MCP client choose a tool. Never include secrets in arguments. The server can log or forward requests. Read-only annotations are self-reported. Results are untrusted text.

When the trusted server has an allowlisted local_time tool, typed questions and matching voice tool calls such as “What time is it?” use that tool automatically. The default comes from the server. New York, Chicago and UTC requests use fixed zone names. The clock must return an English date and time like “Monday, December 21, 2026 09:04 AM EST”. Only the validated time and zone are spoken. No other MCP tool is selected automatically.

The client supports MCP 2025-11-25 JSON over HTTP with a single tools page, no authentication, no redirects and no streaming. It is independent of Hover's incoming MCP bridge.

## Releases

The origin remote is promptadvisers/hover. The fork remote is ogreen111/hover. Keep main an exact upstream mirror, development for new work, custom for tested changes and upstream-test for release candidates. Run `scripts/check-upstream.sh` with GitHub CLI authenticated and Cargo dependencies cached. Use `--verify` to retest, or `--verify-development` for an unpublished development candidate. The script checks ancestry and builds a temporary archive, without switching your checkout. A conflict or diverged branch requires review. No installation or push is performed by the script. Keep the current signed app and previous bundle until live checks pass.

## Finding a control on screen

Try “Point to the Export button” to search only the current view. If Accessibility misses a label, Hover Local can use on-device text recognition. It checks the same location twice and tells you when it found text but could not confirm the control.

To allow scrolling, say or type “Scroll down to find the Export button” or “Scroll up to find the Pricing link” directly in Hover. Use Safety mode with screen access and desktop control enabled. Hover checks the current view first and scrolls up to three times in the requested direction. It stops on a repeated view, a changed window, or an unsafe match. It leaves the page at the last position and never clicks the result. Activity records each scroll and the final location or stopping reason.
