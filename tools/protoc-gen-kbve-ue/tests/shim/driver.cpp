// driver <registry-dir> <out-dir>: dumps every registry as the generated code
// reads it, then runs the six databases over the same files.
#include "Dump.h"

#include "KBVEItemCatalogStore.h"
#include "KBVEItemDatabase.h"
#include "KBVEMapDatabase.h"
#include "KBVENpcDatabase.h"
#include "KBVENpcSpriteAtlasPath.h"
#include "KBVEProfessionDBDatabase.h"
#include "KBVEQuestDatabase.h"
#include "KBVESpellDatabase.h"

bool FKBVEItemCatalogStore::Open(const FString&) { return false; }
void FKBVEItemCatalogStore::Close() {}
bool FKBVEItemCatalogStore::SaveCatalog(const TArray<FKBVEItemDef>&) { return false; }

static int Failures = 0;
#define CHECK(Cond) \
	do { if (!(Cond)) { ++Failures; std::printf("%s:%d: %s\n", __FILE__, __LINE__, #Cond); } } while (0)

static TArray<uint8> Slurp(const std::string& Path)
{
	TArray<uint8> Out;
	CHECK(FFileHelper::LoadFileToArray(Out, Path.c_str()) && Out.Num() > 0);
	return Out;
}

// Every load path the databases share, over one of them.
template <typename TDatabase, typename TCount>
static void CheckLoads(const std::string& File, TCount Count)
{
	const TArray<uint8> Bytes = Slurp(File);
	FSubsystemCollectionBase Collection;
	FShim::Errors.clear();

	TDatabase Db;
	Db.Initialize(Collection);
	CHECK(!Db.IsLoaded() && Count(Db) == 0);
	FShim::Pump();
	CHECK(Db.IsLoaded() && Count(Db) > 0);
	CHECK(Db.OnLoaded.Fired == std::vector<bool>{ true });
	// A key two rows share is the content's to settle; losing a row is not.
	for (const std::string& Error : FShim::Errors)
	{
		std::printf("%s: %s\n", File.c_str(), Error.c_str());
		CHECK(Error.find("left out") == std::string::npos);
	}

	const int32 Rows = Count(Db);
	TArray<uint8> Cut = Bytes;
	Cut.V.pop_back();
	CHECK(!Db.LoadFromBytes(Cut) && Count(Db) == Rows);
	CHECK(!Db.LoadFromFile("/nowhere.binpb") && Count(Db) == Rows);

	// A message written twice over is its lists end to end, so every row repeats.
	TArray<uint8> Twice = Bytes;
	Twice.Append(Bytes.GetData(), Bytes.Num());
	FShim::Errors.clear();
	CHECK(Db.LoadFromBytes(Twice) && Count(Db) == Rows);
	CHECK(static_cast<int32>(FShim::Errors.size()) >= Rows);

	// A slow load does not land over a later one.
	const size_t Fired = Db.OnLoaded.Fired.size();
	Db.LoadFromFileAsync("/nowhere.binpb");
	CHECK(Db.LoadFromFile(File));
	FShim::Pump();
	CHECK(Db.IsLoaded() && Db.OnLoaded.Fired.size() == Fired + 1);

	Db.LoadFromFileAsync(File);
	Db.Deinitialize();
	FShim::Pump();
	CHECK(!Db.IsLoaded());
}

template <typename TRows, typename F>
static int32 Tally(const TRows& Rows, F Has)
{
	int32 Count = 0;
	for (const auto& Row : Rows) Count += Has(Row) ? 1 : 0;
	return Count;
}

static void CheckDefs(const std::string& Dir)
{
	UKBVEItemDatabase Items;
	CHECK(Items.LoadFromFile(Dir + "/itemdb.binpb"));
	for (const FKBVEItemDef& Def : Items.GetAll())
	{
		const FKBVEGenItem* Row = Items.FindRow(Def.Ref);
		CHECK(Row && Row->Key == Def.Key && Items.LookupByKey(Def.Key) == &Def);
	}
	CHECK(Tally(Items.GetAll(), [](const auto& I) { return I.bHasImg; }) > 0);
	CHECK(Tally(Items.GetAll(), [](const auto& I) { return I.Food.ShelfLifeDays > 0.f; }) > 0);
	CHECK(Tally(Items.GetAll(), [](const auto& I) { return I.Weight > 0.f; }) > 0);
	CHECK(Tally(Items.GetAll(), [](const auto& I) { return I.Rarity == EKBVEItemRarity::Uncommon; }) > 0);

	UKBVENpcDatabase Npcs;
	CHECK(Npcs.LoadFromFile(Dir + "/npcdb.binpb"));
	CHECK(Tally(Npcs.GetAll(), [](const auto& N) { return N.Family == FName("humanoid"); }) > 0);
	CHECK(Tally(Npcs.GetAll(), [](const auto& N) { return N.AggroRange > 0.f; }) > 0);
	CHECK(Tally(Npcs.GetAll(), [](const auto& N) { return !N.Calling.IsNone(); }) > 0);
	CHECK(Tally(Npcs.GetAll(), [](const auto& N) { return N.Id.Len() == 26; }) == Npcs.Num());

	UKBVEMapDatabase Map;
	CHECK(Map.LoadFromFile(Dir + "/mapdb.binpb"));
	CHECK(Tally(Map.GetAllObjects(), [](const auto& O) { return O.Type == FName("resource_node"); }) > 0);
	CHECK(Tally(Map.GetAllObjects(), [](const auto& O) { return O.HarvestYield > 0; }) > 0);

	UKBVEProfessionDBDatabase Professions;
	CHECK(Professions.LoadFromFile(Dir + "/professiondb.binpb"));
	CHECK(Tally(Professions.GetAllProfessions(), [](const auto& P) { return P.Category == FString("gathering"); }) > 0);
	CHECK(Tally(Professions.GetAllActions(), [](const auto& A) { return A.FacilityRefs.Num() > 0; }) > 0);
	for (const FKBVEProfessionDef& Def : Professions.GetAllProfessions())
	{
		CHECK(Professions.GetActionsByProfession(Def.Ref).Num() == Def.ActionRefs.Num());
	}

	UKBVEQuestDatabase Quests;
	CHECK(Quests.LoadFromFile(Dir + "/questdb.binpb"));
	CHECK(Tally(Quests.GetAll(), [](const auto& Q) { return Q.CountRequiredObjectives() > 0; }) > 0);
	CHECK(Quests.GetQuestsByCategory(EKBVEQuestCategory::Side).Num() > 0);
}

// No cut of a registry may read out of bounds, which the shim's view aborts on.
static void CheckCuts(const std::string& Dir)
{
	const TArray<uint8> Bytes = Slurp(Dir + "/spelldb.binpb");
	for (int32 Size = 0; Size < Bytes.Num(); ++Size)
	{
		FKBVEGenSpellRegistry Registry;
		KBVERegistry::Decode(TConstArrayView<uint8>(Bytes.GetData(), Size), Registry);
	}
	for (int32 At = 0; At < Bytes.Num(); ++At)
	{
		TArray<uint8> Bad = Bytes;
		Bad[At] = 0xFF;
		FKBVEGenSpellRegistry Registry;
		KBVERegistry::Decode(Bad, Registry);
	}
}

static void CheckTable()
{
	TKBVERegistryTable<int32> Table;
	CHECK(Table.Add("row", "a", 1, 10));
	CHECK(!Table.Add("row", "a", 2, 20));
	CHECK(!Table.Add("row", "", 3, 30));
	CHECK(Table.Add("row", "b", 1, 40));
	CHECK(Table.Num() == 2 && *Table.Find(1) == 10 && *Table.Find(FName("b")) == 40);
	CHECK(!Table.Find(2) && !Table.Find(3));
}

static void CheckStruct()
{
	const uint8 Bytes[] = {
		0x0a, 0x0e, 0x0a, 0x01, 'n', 0x12, 0x09, 0x11, 0, 0, 0, 0, 0, 0, 0xf8, 0x3f, // n: 1.5
		0x0a, 0x07, 0x0a, 0x01, 'b', 0x12, 0x02, 0x20, 0x01,                         // b: true
		0x0a, 0x08, 0x0a, 0x01, 's', 0x12, 0x03, 0x1a, 0x01, 'x',                    // s: "x"
		0x0a, 0x07, 0x0a, 0x01, 'l', 0x12, 0x02, 0x32, 0x00,                         // l: []
	};
	TArray<uint8> Message;
	Message.Add(0x0a);
	Message.Add(static_cast<uint8>(sizeof(Bytes)));
	Message.Append(Bytes, sizeof(Bytes));
	FKBVEWireReader In(Message);
	FKBVERegistryStruct Out;
	CHECK(In.Next());
	In.Read(Out);
	CHECK(In.IsOk() && !In.Next());
	CHECK(Out.Numbers.Num() == 1 && *Out.Numbers.Find("n") == 1.5);
	CHECK(Out.Flags.Num() == 1 && *Out.Flags.Find("b"));
	CHECK(Out.Strings.Num() == 1 && *Out.Strings.Find("s") == FString("x"));
	CHECK(Out.Unread.Num() == 1 && Out.Unread[0] == FString("l"));
}

static void CheckAtlasPath()
{
	CHECK(KBVENpcSpriteAtlasPath("/Game/NPC/Slime/T_Slime_Crawl") == FString("/Game/NPC/Slime/T_Slime_Crawl.T_Slime_Crawl"));
	for (const char* Kept : { "/Game/NPC/T_Slime.T_Slime", "/Game/NPC/", "monks", "" })
	{
		CHECK(KBVENpcSpriteAtlasPath(Kept) == FString(Kept));
	}
}

int main(int, char** Args)
{
	const std::string Dir = Args[1];
	const std::string Out = Args[2];
	FShim::ContentDir = Out;
	CHECK(DumpAll(Dir, Out));

	const auto Num = [](const auto& Db) { return Db.Num(); };
	const std::string Data = Out + "/Data/";
	CheckLoads<UKBVEItemDatabase>(Data + "itemdb.binpb", Num);
	CheckLoads<UKBVENpcDatabase>(Data + "npcdb.binpb", Num);
	CheckLoads<UKBVESpellDatabase>(Data + "spelldb.binpb", Num);
	CheckLoads<UKBVEQuestDatabase>(Data + "questdb.binpb", Num);
	CheckLoads<UKBVEProfessionDBDatabase>(Data + "professiondb.binpb", [](const auto& Db) { return Db.GetAllProfessions().Num(); });
	CheckLoads<UKBVEMapDatabase>(Data + "mapdb.binpb", [](const auto& Db) { return Db.NumObjects(); });
	CheckDefs(Dir);
	CheckCuts(Dir);
	CheckTable();
	CheckStruct();
	CheckAtlasPath();
	return Failures ? 1 : 0;
}
