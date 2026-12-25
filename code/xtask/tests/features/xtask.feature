# xtask.feature Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
Feature: AI2AutoClick xtask build, asset, signing, and isolation invariants

  Scenario: BuildVersion formats vYYYY.MM.DD (N), advances same-day, and resets next day
    When I advance BuildVersion across same-day and next-day dates
    Then versions are "v2026.12.24 (1)", "v2026.12.24 (2)", and "v2026.12.25 (1)"

  Scenario: BuildVersion rejects plist templates missing date or revision placeholders
    When I render a plist with missing placeholders
    Then plist rendering fails

  Scenario: BuildVersion embeds and verifies AI2AC_BUILD stamp bytes
    When I verify a matching AI2AC_BUILD stamp inside binary bytes
    Then stamp verification succeeds

  Scenario: Check scenario summary parser accepts exact passing summary and rejects partial runs
    When I parse valid and failed Cucumber summary lines
    Then only the wholly passing summary returns its positive count

  Scenario: Safe path helper rejects parent traversal paths
    When I validate a path containing parent directory segments
    Then safe path validation rejects it

  Scenario: Bundle inventory includes ai2ac, ai2autoclick-mcp, Info.plist, LICENSE.txt, and 13 artwork files
    When I inspect the bundle inventory paths
    Then bundle paths include ai2ac, ai2autoclick-mcp, Info.plist, LICENSE.txt, and 13 artwork files

  Scenario: Signing identity resolver honors AI2AC_SIGN_IDENTITY override
    When I resolve the signing identity with AI2AC_SIGN_IDENTITY set to "-"
    Then the resolved signing identity is "-"

  Scenario: Cargo tree proves feature-isolated dependency boundaries across runtime crates
    When I inspect cargo tree graphs for backend, native, and client profiles
    Then default backend has zero dependencies and ffi/default client graphs exclude rmcp and tokio
# end xtask.feature
