import unittest

from rest_contract import ContractError, mismatches, plugin_calls, plugin_sources, server_sources, standardize_case

BARE_RESULT = "services/rows answers {success, errorMessage} only, so the field keeps its default"
NOT_IN_ZONE_INFO = "ServerInstanceInfo carries no such column, so the field keeps its default"

# Mismatches accepted for now, each with its reason. One that stops happening fails the test.
KNOWN = {
    "/api/Users/RegisterUser: reads UserSessionGUID": BARE_RESULT,
    "/api/Users/CreateCharacter: reads CharacterName": BARE_RESULT,
    "/api/Users/CreateCharacter: reads ClassName": BARE_RESULT,
    "/api/Users/CreateCharacter: reads CharacterLevel": BARE_RESULT,
    "/api/Users/CreateCharacter: reads StartingMapName": BARE_RESULT,
    "/api/Users/CreateCharacter: reads X": BARE_RESULT,
    "/api/Users/CreateCharacter: reads Y": BARE_RESULT,
    "/api/Users/CreateCharacter: reads Z": BARE_RESULT,
    "/api/Instance/GetZoneInstance: reads WorldServerID": NOT_IN_ZONE_INFO,
    "/api/Instance/GetZoneInstance: reads ServerIP": "the server answers InternalServerIP, which is not the public address",
    "/api/Instance/GetZoneInstance: reads Port": NOT_IN_ZONE_INFO,
    "/api/Instance/GetZoneInstance: reads SoftPlayerCap": NOT_IN_ZONE_INFO,
    "/api/Instance/GetZoneInstance: reads HardPlayerCap": NOT_IN_ZONE_INFO,
    "/api/Instance/GetZoneInstance: reads NumberOfReportedPlayers": NOT_IN_ZONE_INFO,
}

CHARACTERS = "Private/ROWSCharacterSubsystem.cpp"
INSTANCES = "Private/ROWSInstanceSubsystem.cpp"
CORE = "Private/ROWSSubsystem.cpp"


class Contract(unittest.TestCase):
    def test_the_plugin_matches_the_server(self):
        found = mismatches(plugin_sources(), server_sources())
        new, stale = sorted(found - set(KNOWN)), sorted(set(KNOWN) - found)
        self.assertFalse(new, "the plugin and services/rows disagree; fix one, or list it in KNOWN with a reason")
        self.assertFalse(stale, "no longer happens; delete from KNOWN")

    def test_every_known_mismatch_has_a_reason(self):
        self.assertEqual([k for k, reason in KNOWN.items() if not reason.strip()], [])


class Detects(unittest.TestCase):
    """Breaks one side of the real sources and expects exactly that mismatch to appear."""

    def setUp(self):
        self.plugin, self.server = plugin_sources(), server_sources()
        self.before = mismatches(self.plugin, self.server)

    def swap(self, sources, name, old, new):
        self.assertIn(old, sources[name], "the fixture text moved; update this test")
        sources[name] = sources[name].replace(old, new)

    def expect(self, *problems):
        self.assertEqual(mismatches(self.plugin, self.server) - self.before, set(problems))

    def test_a_removed_route(self):
        self.swap(self.server, "rest/auth.rs", '"/api/Users/Logout", post', '"/api/Users/SignOut", post')
        self.expect("/api/Users/Logout: no such POST route")

    def test_a_route_that_is_no_longer_a_post(self):
        self.swap(self.server, "rest/auth.rs", '"/api/Users/Logout", post', '"/api/Users/Logout", get')
        self.expect("/api/Users/Logout: no such POST route")

    def test_a_key_the_server_does_not_read(self):
        self.swap(self.plugin, CHARACTERS, 'TEXT("defaultSetName")', 'TEXT("className")')
        route = "/api/Users/CreateCharacterUsingDefaultCharacterValues"
        self.expect(f"{route}: sends className", f"{route}: omits defaultSetName")

    def test_a_renamed_server_field_inside_the_wrapper(self):
        self.swap(self.server, "rest/instances.rs", "number_of_connected_players: i32", "player_count: i32")
        route = "/api/Instance/UpdateNumberOfPlayers"
        self.expect(f"{route}: sends request.numberOfConnectedPlayers", f"{route}: omits request.playerCount")

    def test_a_key_in_a_printf_body(self):
        self.swap(self.plugin, INSTANCES, r"\"launcherGUID\"", r"\"launcher\"")
        route = "/api/Instance/RegisterLauncher"
        self.expect(f"{route}: sends request.launcher", f"{route}: omits request.launcherGuid")

    def test_a_missing_wrapper(self):
        self.swap(self.plugin, INSTANCES, 'SetObjectField(TEXT("request"), Payload)', 'SetStringField(TEXT("request"), Payload)')
        self.swap(self.plugin, INSTANCES, "Payload->Set", "Json->Set")
        route = "/api/Instance/UpdateNumberOfPlayers"
        self.expect(
            f"{route}: nesting of request",
            f"{route}: sends zoneInstanceId",
            f"{route}: sends numberOfConnectedPlayers",
        )

    def test_a_converter_key_the_alias_stops_accepting(self):
        self.swap(self.server, "rest/auth.rs", ', alias = "userSessionGUId"', "")
        route = "/api/Users/CreateCharacter"
        self.expect(f"{route}: sends userSessionGUId", f"{route}: omits userSessionGUID")

    def test_a_response_field_the_server_drops(self):
        self.swap(self.server, "models.rs", "    pub gold: i32,\n", "")
        self.expect("/api/Users/GetAllCharacters: reads Gold")

    def test_an_array_parsed_as_an_object(self):
        self.swap(self.plugin, CHARACTERS, "ParseJsonArrayResponse(", "ParseJsonResponse(Request, ")
        self.expect("/api/Users/GetAllCharacters: response is an array")

    def test_a_handler_that_ignores_the_envelope(self):
        self.swap(self.plugin, CHARACTERS, 'ParseJsonResponse(Request, Response, bWasSuccessful, TEXT("Persistence")', "Skip((")
        self.plugin[CHARACTERS] = self.plugin[CHARACTERS].replace("Skip((, ErrorMsg, Json))", "Skip())")
        self.expect(
            "/api/Characters/UpdateAllPlayerPositions: ignores success",
            "/api/Characters/UpdateCharacterStats: ignores success",
            "/api/Characters/PlayerLogout: ignores success",
        )

    def test_the_shared_parser_losing_its_envelope_check(self):
        self.swap(self.plugin, CORE, 'TryGetBoolField(TEXT("success")', 'TryGetBoolField(TEXT("ok")')
        self.assertIn("/api/Instance/RegisterLauncher: ignores success", mismatches(self.plugin, self.server))

    def test_a_call_it_cannot_read(self):
        self.swap(self.plugin, CHARACTERS, 'TEXT("api/Users/RemoveCharacter")', "RemovePath")
        with self.assertRaises(ContractError):
            plugin_calls(self.plugin)


class Names(unittest.TestCase):
    def test_unreal_rewrites_every_ID(self):
        self.assertEqual(standardize_case("UserSessionGUID"), "userSessionGUId")
        self.assertEqual(standardize_case("CharacterName"), "characterName")


if __name__ == "__main__":
    unittest.main()
