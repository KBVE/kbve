#include "KBVEPerfSubsystem.h"
#include "KBVEPerf.h"

#include "CoreGlobals.h"
#include "Engine/Engine.h"
#include "RHI.h"
#include "RenderCore.h"
#include "RHIStats.h"
#include "RenderingThread.h"
#include "RenderTimer.h"
#include "HAL/IConsoleManager.h"
#include "HAL/PlatformTLS.h"
#include "HttpPath.h"
#include "HttpResultCallback.h"
#include "HttpServerModule.h"
#include "HttpServerRequest.h"
#include "HttpServerResponse.h"
#include "IHttpRouter.h"
#include "RenderCore.h"

#if STATS
#include "Stats/StatsData.h"
#endif
#include "Interfaces/IPluginManager.h"
#include "HAL/FileManager.h"
#include "Misc/ConfigCacheIni.h"
#include "Misc/FileHelper.h"
#include "Misc/Guid.h"
#include "Misc/Parse.h"
#include "Misc/Paths.h"
#include "Misc/StringOutputDevice.h"
#include "Policies/CondensedJsonPrintPolicy.h"
#include "Serialization/JsonWriter.h"

DEFINE_LOG_CATEGORY_STATIC(LogKBVEPerf, Log, All);

static TAutoConsoleVariable<int32> CVarPerf(
	TEXT("kbve.perf"), 0,
	TEXT("Master switch for KBVEPerf collection. 0 = off (zero overhead), 1 = on."),
	ECVF_Default);

static TAutoConsoleVariable<FString> CVarPerfCategories(
	TEXT("kbve.perf.categories"), TEXT(""),
	TEXT("Comma-separated category allow-list (e.g. \"Grass,Terrain\"). Empty = all categories."),
	ECVF_Default);

static TAutoConsoleVariable<int32> CVarPerfPort(
	TEXT("kbve.perf.port"), 8099,
	TEXT("Port for the KBVEPerf HTTP /perf JSON readout."),
	ECVF_Default);

static TAutoConsoleVariable<int32> CVarPerfExec(
	TEXT("kbve.perf.exec"), 0,
	TEXT("Allow /exec to run allow-listed console commands over HTTP. 0 = readout only (default), 1 = allow."),
	ECVF_Default);

static TAutoConsoleVariable<int32> CVarPerfOverlay(
	TEXT("kbve.perf.overlay"), 0,
	TEXT("Draw the KBVEPerf on-screen overlay of the worst ops. 0 = off, 1 = on."),
	ECVF_Default);

static TAutoConsoleVariable<float> CVarPerfWindow(
	TEXT("kbve.perf.window"), 5.0f,
	TEXT("Seconds of history the windowed figures in /perf are taken over."),
	ECVF_Default);

static TAutoConsoleVariable<float> CVarPerfThreshold(
	TEXT("kbve.perf.threshold"), 3.0f,
	TEXT("Log sink threshold in milliseconds; scopes slower than this emit a [KBVEPerf] warning."),
	ECVF_RenderThreadSafe);

/**
 * What counts as a hitch, as a multiple of what the window is otherwise doing.
 *
 * Relative rather than absolute because the question is not answerable in
 * milliseconds alone: a 30 ms frame is a stutter in a session running at 120 and
 * is business as usual in one running at 33. What a player notices is the frame
 * that is much worse than the frames around it, so that is what is counted.
 *
 * The median is the comparison rather than the mean, because the thing being
 * measured is exactly the kind of outlier that drags a mean towards itself and
 * then hides under it.
 */
static TAutoConsoleVariable<float> CVarPerfHitch(
	TEXT("kbve.perf.hitch"), 2.0f,
	TEXT("A frame this many times the window median counts as a hitch."),
	ECVF_Default);

/**
 * The floor under that multiple.
 *
 * Without it, a steady session counts its ordinary jitter: at a 2 ms median,
 * twice the median is 4 ms, and frames like that are noise rather than
 * something anybody felt. Nothing under this is a hitch however far above the
 * median it is.
 */
static TAutoConsoleVariable<float> CVarPerfHitchFloor(
	TEXT("kbve.perf.hitchFloorMs"), 20.0f,
	TEXT("No frame shorter than this counts as a hitch, whatever the median is."),
	ECVF_Default);

namespace
{
	constexpr int32 SampleCap = 256;
	constexpr int32 FrameCap = 512;

	/**
	 * The samples taken inside the window, sorted, with whatever percentile is
	 * asked for.
	 *
	 * Returns nothing at all rather than a zero for an empty window: an op that
	 * has not run in the last few seconds has no recent cost, which is a
	 * different statement from costing nothing, and a readout that says 0.000
	 * for both is the readout that sent us chasing a spike that had stopped
	 * happening minutes earlier.
	 */
	bool WindowOf(const TArray<float>& Samples, const TArray<double>& At, double Since,
		TArray<float>& Out)
	{
		Out.Reset();
		const int32 Num = FMath::Min(Samples.Num(), At.Num());
		for (int32 I = 0; I < Num; ++I)
		{
			if (At[I] >= Since)
			{
				Out.Add(Samples[I]);
			}
		}
		Out.Sort();
		return Out.Num() > 0;
	}

	float Pick(const TArray<float>& Sorted, float Fraction)
	{
		if (Sorted.Num() == 0)
		{
			return 0.0f;
		}
		const int32 At = FMath::Clamp(static_cast<int32>(Fraction * (Sorted.Num() - 1)), 0,
			Sorted.Num() - 1);
		return Sorted[At];
	}

	using FPerfJson = TJsonWriter<TCHAR, TCondensedJsonPrintPolicy<TCHAR>>;

	FString JsonObject(TFunctionRef<void(FPerfJson&)> WriteFields)
	{
		FString Out;
		const TSharedRef<FPerfJson> Json =
			TJsonWriterFactory<TCHAR, TCondensedJsonPrintPolicy<TCHAR>>::Create(&Out);
		Json->WriteObjectStart();
		WriteFields(*Json);
		Json->WriteObjectEnd();
		Json->Close();
		return Out;
	}

	FString JsonError(const FString& Message)
	{
		return JsonObject([&Message](FPerfJson& Json) { Json.WriteValue(TEXT("error"), Message); });
	}

	void WriteCount(FPerfJson& Json, const FString& Name, double Value)
	{
		Json.WriteObjectStart();
		Json.WriteValue(TEXT("name"), Name);
		Json.WriteValue(TEXT("value"), FMath::IsFinite(Value) ? Value : 0.0);
		Json.WriteObjectEnd();
	}

	TUniquePtr<FHttpServerResponse> JsonResponse(const FString& Body,
		EHttpServerResponseCodes Code = EHttpServerResponseCodes::Ok)
	{
		TUniquePtr<FHttpServerResponse> Response =
			FHttpServerResponse::Create(Body, TEXT("application/json"));
		Response->Code = Code;
		Response->Headers.Add(TEXT("Cache-Control"), { TEXT("no-store") });
		return Response;
	}

	const TCHAR* ListenerSection = TEXT("HTTPServer.Listeners");
	const TCHAR* ListenerKey = TEXT("ListenerOverrides");

	FString LoopbackEntry(int32 Port)
	{
		return FString::Printf(TEXT("(Port=%d,BindAddress=127.0.0.1)"), Port);
	}

	/** A page elsewhere that rebinds its DNS name to this machine still sends that name. */
	bool IsLocalHost(const FHttpServerRequest& Request, int32 Port)
	{
		const TArray<FString>* Host = Request.Headers.Find(TEXT("Host"));
		if (!Host || Host->Num() != 1)
		{
			return false;
		}
		const FString Sent = (*Host)[0].TrimStartAndEnd();
		return Sent.Equals(FString::Printf(TEXT("127.0.0.1:%d"), Port))
			|| Sent.Equals(FString::Printf(TEXT("localhost:%d"), Port), ESearchCase::IgnoreCase);
	}

	constexpr int32 RecentCap = 256;
	constexpr uint64 OverlayKeyBase = 0x4B56455046ULL;
}

void UKBVEPerfSubsystem::Initialize(FSubsystemCollectionBase& Collection)
{
	Super::Initialize(Collection);

	Stats = MakeShared<FKBVEPerfStats, ESPMode::ThreadSafe>();
	FKBVEPerf::SetStats(Stats);

	MasterCVar = CVarPerf.AsVariable();
	MasterCVar->SetOnChangedCallback(
		FConsoleVariableDelegate::CreateWeakLambda(this, [this](IConsoleVariable*) { ApplyEnabledState(); }));
	CVarPerfCategories.AsVariable()->SetOnChangedCallback(
		FConsoleVariableDelegate::CreateWeakLambda(this, [this](IConsoleVariable*) { RebuildCategoryFilter(); }));

	// The port has to be able to move after the server is up. Command lines set
	// these one at a time and in the order they were written, so `kbve.perf 1`
	// ahead of `kbve.perf.port N` binds the default and then hears about the port
	// it was supposed to use -- which, before this, it ignored.
	CVarPerfPort.AsVariable()->SetOnChangedCallback(
		FConsoleVariableDelegate::CreateWeakLambda(this, [this](IConsoleVariable*)
		{
			if (bHttpActive && BoundPort != CVarPerfPort.GetValueOnGameThread())
			{
				StopHttp();
				StartHttp();
			}
		}));

	RebuildCategoryFilter();
	ApplyEnabledState();

	TickHandle = FTSTicker::GetCoreTicker().AddTicker(
		FTickerDelegate::CreateUObject(this, &UKBVEPerfSubsystem::Tick));
}

void UKBVEPerfSubsystem::Deinitialize()
{
	if (TickHandle.IsValid())
	{
		FTSTicker::GetCoreTicker().RemoveTicker(TickHandle);
		TickHandle.Reset();
	}

	if (MasterCVar)
	{
		MasterCVar->SetOnChangedCallback(FConsoleVariableDelegate());
		MasterCVar = nullptr;
	}
	CVarPerfCategories.AsVariable()->SetOnChangedCallback(FConsoleVariableDelegate());
	CVarPerfPort.AsVariable()->SetOnChangedCallback(FConsoleVariableDelegate());

	StopStats();
	StopHttp();
	FKBVEPerf::SetMasterEnabled(false);
	FKBVEPerf::SetStats(nullptr);

	Super::Deinitialize();
}


#if STATS
namespace
{
	/**
	 * What to publish, and what to call it.
	 *
	 * Named through GET_STATFNAME rather than by their display strings, so a stat
	 * that is renamed upstream is a compile error here instead of a counter that
	 * quietly reads zero forever.
	 *
	 * Chosen to answer one question between them: of everything the renderer
	 * considered, how much did it throw away and how much did it draw. Processed
	 * against culled and occluded is the whole argument about whether anything is
	 * being drawn that does not matter -- and occlusion queries is what that
	 * answer costs, because culling is not free either.
	 */
	/**
	 * The same name with its number component removed.
	 *
	 * GET_STATFNAME returns an FName that carries a number; the same stat arriving
	 * in the stream carries none. FName equality includes that number, so the two
	 * never compare equal despite printing identically -- which is a mismatch that
	 * cannot be seen by reading the log, only by reading the trailing digits.
	 */
	FName Bare(const FName Name)
	{
		return FName(Name, 0);
	}

	void BuildWatchList(TMap<FName, FName>& Out)
	{
		Out.Reset();
		Out.Add(Bare(GET_STATFNAME(STAT_ProcessedPrimitives)), FName(TEXT("Scene.Processed")));
		Out.Add(Bare(GET_STATFNAME(STAT_CulledPrimitives)), FName(TEXT("Scene.FrustumCulled")));
		Out.Add(Bare(GET_STATFNAME(STAT_OccludedPrimitives)), FName(TEXT("Scene.Occluded")));
		Out.Add(Bare(GET_STATFNAME(STAT_StaticallyOccludedPrimitives)),
			FName(TEXT("Scene.StaticallyOccluded")));
		Out.Add(Bare(GET_STATFNAME(STAT_OcclusionQueries)), FName(TEXT("Scene.OcclusionQueries")));
		Out.Add(Bare(GET_STATFNAME(STAT_VisibleStaticMeshElements)), FName(TEXT("Scene.VisibleStatic")));
		Out.Add(Bare(GET_STATFNAME(STAT_VisibleDynamicPrimitives)), FName(TEXT("Scene.VisibleDynamic")));
		Out.Add(Bare(GET_STATFNAME(STAT_MeshDrawCalls)), FName(TEXT("Scene.MeshDrawCalls")));
	}
}
#endif

void UKBVEPerfSubsystem::StartStats()
{
#if STATS
	if (StatsEnableCount > 0)
	{
		return;
	}

	BuildWatchList(Watched);

	// Collection is off unless somebody is holding it on, and a group is dormant
	// unless somebody has asked for it. Both are counted rather than boolean, so
	// this has to be released exactly once -- hence the guard above and the count
	// below rather than a bare pair of calls.
	StatsPrimaryEnableAdd();
	++StatsEnableCount;

	// Through the command rather than SetHighPerformanceEnableForGroup, and not
	// for tidiness: a group that has not registered yet -- which is every
	// renderer group at engine startup, because nothing has declared a stat in
	// it -- is simply not found by the setter, which then does nothing at all.
	// The command remembers the intent in EnableForNewGroup and applies it when
	// the group appears. That silent no-op is why this read zero for a whole
	// evening while the listener sat there receiving three thousand messages a
	// frame and matching none of them.
	IStatGroupEnableManager& Groups = IStatGroupEnableManager::Get();
	Groups.StatGroupEnableManagerCommand(TEXT("enable initviews"));
	Groups.StatGroupEnableManagerCommand(TEXT("enable scenerendering"));

	StatsHandle = FStatsThreadState::GetLocalState().NewFrameDelegate.AddUObject(
		this, &UKBVEPerfSubsystem::OnStatsFrame);

#endif
}

void UKBVEPerfSubsystem::StopStats()
{
#if STATS
	if (StatsEnableCount <= 0)
	{
		return;
	}

	if (StatsHandle.IsValid())
	{
		FStatsThreadState::GetLocalState().NewFrameDelegate.Remove(StatsHandle);
		StatsHandle.Reset();
	}

	IStatGroupEnableManager& Groups = IStatGroupEnableManager::Get();
	Groups.StatGroupEnableManagerCommand(TEXT("disable initviews"));
	Groups.StatGroupEnableManagerCommand(TEXT("disable scenerendering"));

	StatsPrimaryEnableAdd(-1);
	--StatsEnableCount;

	FScopeLock Lock(&Mutex);
	Scene.Reset();
#endif
}

void UKBVEPerfSubsystem::OnStatsFrame(int64 Frame)
{
#if STATS
	// On the stats thread, and reading a frame that has already been condensed:
	// the counters are whole numbers collected for a frame that is over, so there
	// is nothing to sample and nothing to race against but our own map.
	const FStatsThreadState& State = FStatsThreadState::GetLocalState();
	if (Frame < State.GetOldestValidFrame() || Frame > State.GetLatestValidFrame())
	{
		return;
	}

	TMap<FName, double> Collected;
	for (const FStatMessage& Message : State.GetCondensedHistory(Frame))
	{
		// The raw name: GET_STATFNAME hands back the encoded FName, group and
		// description and all, which is exactly what the stream carries.
		const FName* Label = Watched.Find(Bare(Message.NameAndInfo.GetRawName()));
		if (!Label)
		{
			continue;
		}

		// Counters are int64 here; anything else is a cycle stat we did not ask
		// for, and guessing at its packing would publish nonsense.
		if (Message.NameAndInfo.GetField<EStatDataType>() == EStatDataType::ST_int64)
		{
			Collected.Add(*Label, static_cast<double>(Message.GetValue_int64()));
		}
	}

	// Merged rather than assigned. A counter is only in the stream on the frames
	// it was touched, so replacing wholesale means every frame that happens not
	// to mention occlusion blanks the occlusion number.
	FScopeLock Lock(&Mutex);
	for (const TPair<FName, double>& Pair : Collected)
	{
		Scene.Add(Pair.Key, Pair.Value);
	}
#endif
}

void UKBVEPerfSubsystem::ResetStats()
{
	{
		FScopeLock StatsLock(&Stats->Mutex);
		Stats->Ops.Reset();
		Stats->Counts.Reset();
		Stats->Recent.Reset();
		Stats->RecentHead = 0;
	}

	FScopeLock Lock(&Mutex);
	FrameMs.Reset();
	FrameAt.Reset();
	FrameHead = 0;
}

void UKBVEPerfSubsystem::ApplyEnabledState()
{
	const bool bOn = CVarPerf.GetValueOnGameThread() != 0;
	FKBVEPerf::SetMasterEnabled(bOn);

	if (bOn)
	{
		StartStats();
	}
	else
	{
		StopStats();
	}

	// The page and the collection are two switches, and in the editor only one
	// of them is off by default.
	//
	// Serving only while collecting made the readout unreachable exactly when it
	// was wanted: a page that does not exist until collection is on cannot be
	// the thing that turns collection on, and it went away again the moment Play
	// stopped -- which is the one moment there is something worth reading. An
	// idle listener on a loopback port costs nothing; the collection is the part
	// with a cost, and that stays behind `kbve.perf`.
	//
	// Outside the editor there is nothing to serve until somebody asks, so the
	// old coupling stands.
	if (bOn || WITH_EDITOR)
	{
		StartHttp();
	}
	else
	{
		StopHttp();
	}
}

void UKBVEPerfSubsystem::RebuildCategoryFilter()
{
	const FString Raw = CVarPerfCategories.GetValueOnGameThread();
	TSet<FName> Set;
	bool bAll = Raw.IsEmpty();
	if (!bAll)
	{
		TArray<FString> Parts;
		Raw.ParseIntoArray(Parts, TEXT(","), true);
		for (FString& Part : Parts)
		{
			Part.TrimStartAndEndInline();
			if (!Part.IsEmpty())
			{
				Set.Add(FName(*Part));
			}
		}
		bAll = Set.Num() == 0;
	}

	bAllCategories = bAll;
	CategoryFilter = Set;
	FKBVEPerf::SetCategories(Set, bAll);
}

bool UKBVEPerfSubsystem::IsCategoryEnabled(FName Category) const
{
	return bAllCategories || CategoryFilter.Contains(Category);
}

void FKBVEPerfStats::SubmitScope(FName Name, double Ms)
{
	{
		FScopeLock Lock(&Mutex);
		FKBVEPerfOpStat& Stat = Ops.FindOrAdd(Name);
		Stat.Count++;
		Stat.LastMs = Ms;
		Stat.MaxMs = FMath::Max(Stat.MaxMs, Ms);
		Stat.SumMs += Ms;
		const double At = FPlatformTime::Seconds();
		if (Stat.Samples.Num() < SampleCap)
		{
			Stat.Samples.Add(static_cast<float>(Ms));
			Stat.SampleAt.Add(At);
		}
		else
		{
			Stat.Samples[Stat.SampleHead] = static_cast<float>(Ms);
			Stat.SampleAt[Stat.SampleHead] = At;
			Stat.SampleHead = (Stat.SampleHead + 1) % SampleCap;
		}

		FKBVEPerfEvent Event;
		Event.Name = Name;
		Event.Ms = Ms;
		Event.Frame = GFrameCounter;
		Event.ThreadId = FPlatformTLS::GetCurrentThreadId();
		if (Recent.Num() < RecentCap)
		{
			Recent.Add(Event);
		}
		else
		{
			Recent[RecentHead] = Event;
			RecentHead = (RecentHead + 1) % RecentCap;
		}
	}

	const float Threshold = CVarPerfThreshold.GetValueOnAnyThread();
	if (Ms > Threshold)
	{
		UE_LOG(LogKBVEPerf, Warning, TEXT("[KBVEPerf] %s %.1fms"), *Name.ToString(), Ms);
	}
}

void FKBVEPerfStats::SubmitCount(FName Name, double Value)
{
	FScopeLock Lock(&Mutex);
	Counts.FindOrAdd(Name) = Value;
}

FString UKBVEPerfSubsystem::BuildJson() const
{
	FScopeLock Lock(&Mutex);
	FScopeLock StatsLock(&Stats->Mutex);

	const double Window = FMath::Max(CVarPerfWindow.GetValueOnAnyThread(), 0.1f);
	const double Since = FPlatformTime::Seconds() - Window;
	// What the last few seconds looked like, which is the question somebody
	// watching a live readout is asking. A frame much longer than its neighbours
	// is counted rather than averaged away: one 40ms frame in a hundred is
	// invisible in a mean and is the whole of what a player feels.
	TArray<float> Frames;
	const bool bFrames = WindowOf(FrameMs, FrameAt, Since, Frames);

	// Derived from the window rather than fixed, and reported alongside the
	// count so the count can be read. This used to borrow kbve.perf.threshold,
	// which is the log sink's limit for a single op scope -- 3 ms, a sensible
	// number for a scope and an absurd one for a frame, so every frame of a 60
	// fps session was a hitch and the field said nothing.
	const float Median = bFrames ? Pick(Frames, 0.50f) : 0.0f;
	const float Hitch = FMath::Max(
		Median * FMath::Max(CVarPerfHitch.GetValueOnAnyThread(), 1.0f),
		CVarPerfHitchFloor.GetValueOnAnyThread());

	int32 Hitches = 0;
	float WorstHitchMs = 0.0f;
	for (const float At : Frames)
	{
		if (At > Hitch)
		{
			++Hitches;
			WorstHitchMs = FMath::Max(WorstHitchMs, At);
		}
	}

	return JsonObject([&](FPerfJson& Json)
	{
		Json.WriteValue(TEXT("enabled"), CVarPerf.GetValueOnGameThread() != 0);
		Json.WriteValue(TEXT("frame"), static_cast<int64>(GFrameCounter));
		Json.WriteValue(TEXT("fps"), static_cast<double>(CachedFps));
		Json.WriteValue(TEXT("gameMs"), CachedGameMs);
		Json.WriteValue(TEXT("renderMs"), CachedRenderMs);
		Json.WriteValue(TEXT("gpuMs"), CachedGpuMs);
		Json.WriteValue(TEXT("rhiMs"), CachedRhiMs);
		Json.WriteValue(TEXT("windowSec"), Window);
		Json.WriteValue(TEXT("windowFrames"), Frames.Num());
		Json.WriteValue(TEXT("frameP50Ms"), static_cast<double>(Median));
		Json.WriteValue(TEXT("frameP95Ms"), static_cast<double>(Pick(Frames, 0.95f)));
		Json.WriteValue(TEXT("frameP99Ms"), static_cast<double>(Pick(Frames, 0.99f)));
		Json.WriteValue(TEXT("frameMaxMs"), static_cast<double>(Pick(Frames, 1.0f)));
		Json.WriteValue(TEXT("hitches"), Hitches);
		Json.WriteValue(TEXT("hitchOverMs"), static_cast<double>(Hitch));
		Json.WriteValue(TEXT("worstHitchMs"), static_cast<double>(WorstHitchMs));

		Json.WriteArrayStart(TEXT("ops"));
		for (const TPair<FName, FKBVEPerfOpStat>& Pair : Stats->Ops)
		{
			const FKBVEPerfOpStat& Stat = Pair.Value;

			TArray<float> Sorted = Stat.Samples;
			Sorted.Sort();

			TArray<float> Win;
			WindowOf(Stat.Samples, Stat.SampleAt, Since, Win);
			double WinSum = 0.0;
			for (const float At : Win)
			{
				WinSum += At;
			}

			Json.WriteObjectStart();
			Json.WriteValue(TEXT("name"), Pair.Key.ToString());
			Json.WriteValue(TEXT("count"), static_cast<int64>(Stat.Count));
			Json.WriteValue(TEXT("lastMs"), Stat.LastMs);
			Json.WriteValue(TEXT("maxMs"), Stat.MaxMs);
			Json.WriteValue(TEXT("avgMs"), Stat.Count > 0 ? Stat.SumMs / static_cast<double>(Stat.Count) : 0.0);
			Json.WriteValue(TEXT("p95Ms"), static_cast<double>(Pick(Sorted, 0.95f)));
			Json.WriteValue(TEXT("winCount"), Win.Num());
			Json.WriteValue(TEXT("winAvgMs"), Win.Num() > 0 ? WinSum / Win.Num() : 0.0);
			Json.WriteValue(TEXT("winP95Ms"), static_cast<double>(Pick(Win, 0.95f)));
			Json.WriteValue(TEXT("winMaxMs"), static_cast<double>(Pick(Win, 1.0f)));
			Json.WriteObjectEnd();
		}
		Json.WriteArrayEnd();

		Json.WriteArrayStart(TEXT("counts"));
		if (CachedDrawCalls > 0 || CachedPrimitives > 0)
		{
			WriteCount(Json, TEXT("RHI.DrawCalls"), CachedDrawCalls);
			WriteCount(Json, TEXT("RHI.Triangles"), CachedPrimitives);
		}
		for (const TPair<FName, double>& Pair : Scene)
		{
			WriteCount(Json, Pair.Key.ToString(), Pair.Value);
		}
		for (const TPair<FName, double>& Pair : Stats->Counts)
		{
			WriteCount(Json, Pair.Key.ToString(), Pair.Value);
		}
		Json.WriteArrayEnd();
	});
}

FString UKBVEPerfSubsystem::TokenFile(int32 Port)
{
	return FPaths::ProjectSavedDir() / TEXT("KBVEPerf") / FString::Printf(TEXT("token-%d.txt"), Port);
}

bool UKBVEPerfSubsystem::Authorized(const FHttpServerRequest& Request) const
{
	const TArray<FString>* Sent = Request.Headers.Find(TEXT("X-KBVEPerf-Token"));
	return !Token.IsEmpty() && Sent && Sent->Num() == 1
		&& (*Sent)[0].Equals(Token, ESearchCase::CaseSensitive);
}

void UKBVEPerfSubsystem::StartHttp()
{
	if (bHttpActive)
	{
		return;
	}

	const int32 Port = CVarPerfPort.GetValueOnGameThread();
	FHttpServerModule& Server = FHttpServerModule::Get();
	PinListener(Port);
	Router = Server.GetHttpRouter(Port, /*bFailOnBindFailure=*/true);
	if (!Router.IsValid())
	{
		UE_LOG(LogKBVEPerf, Warning, TEXT("KBVEPerf failed to acquire HTTP router on port %d"), Port);
		StopHttp();
		return;
	}

	const auto Bind = [this, Port](const TCHAR* Path, EHttpServerRequestVerbs Verb, const FHttpRequestHandler& Handler)
	{
		FHttpRouteHandle Handle = Router->BindRoute(FHttpPath(Path), Verb, Handler);
		if (!Handle.IsValid())
		{
			UE_LOG(LogKBVEPerf, Warning, TEXT("KBVEPerf failed to bind %s on port %d"), Path, Port);
			StopHttp();
			return false;
		}
		RouteHandles.Add(Handle);
		return true;
	};

	if (!Bind(TEXT("/perf"), EHttpServerRequestVerbs::VERB_GET, FHttpRequestHandler::CreateWeakLambda(this,
		[this](const FHttpServerRequest& Request, const FHttpResultCallback& OnComplete)
		{
			OnComplete(JsonResponse(BuildJson()));
			return true;
		})))
	{
		return;
	}

	if (!Bind(TEXT("/reset"), EHttpServerRequestVerbs::VERB_POST, FHttpRequestHandler::CreateWeakLambda(this,
		[this](const FHttpServerRequest& Request, const FHttpResultCallback& OnComplete)
		{
			if (!Authorized(Request))
			{
				OnComplete(JsonResponse(JsonError(TEXT("bad token")), EHttpServerResponseCodes::Denied));
				return true;
			}
			ResetStats();
			OnComplete(JsonResponse(JsonObject([](FPerfJson& Json) { Json.WriteValue(TEXT("reset"), true); })));
			return true;
		})))
	{
		return;
	}

#if WITH_EDITOR
	if (!Bind(TEXT("/exec"), EHttpServerRequestVerbs::VERB_POST, FHttpRequestHandler::CreateWeakLambda(this,
		[this](const FHttpServerRequest& Request, const FHttpResultCallback& OnComplete)
		{
			static const TCHAR* Allowed[] = { TEXT("kbve."), TEXT("r."), TEXT("stat "),
				TEXT("showflag."), TEXT("t.MaxFPS"), TEXT("fx."), TEXT("sg.") };

			if (!Authorized(Request))
			{
				OnComplete(JsonResponse(JsonError(TEXT("bad token")), EHttpServerResponseCodes::Denied));
				return true;
			}

			const FUTF8ToTCHAR Sent(reinterpret_cast<const ANSICHAR*>(Request.Body.GetData()), Request.Body.Num());
			const FString Wanted = FString(Sent.Length(), Sent.Get()).TrimStartAndEnd();

			bool bAllowed = false;
			for (const TCHAR* Prefix : Allowed)
			{
				bAllowed |= Wanted.StartsWith(Prefix, ESearchCase::IgnoreCase);
			}

			if (CVarPerfExec.GetValueOnGameThread() == 0)
			{
				OnComplete(JsonResponse(JsonError(TEXT("kbve.perf.exec is 0"))));
				return true;
			}
			if (Wanted.IsEmpty())
			{
				OnComplete(JsonResponse(JsonError(TEXT("no command"))));
				return true;
			}
			if (!bAllowed)
			{
				OnComplete(JsonResponse(JsonError(TEXT("not allow-listed: kbve. r. stat showflag. t.MaxFPS fx. sg."))));
				return true;
			}

			FStringOutputDevice Output;
			if (GEngine)
			{
				UWorld* World = nullptr;
				for (const FWorldContext& Context : GEngine->GetWorldContexts())
				{
					if (Context.WorldType == EWorldType::PIE || Context.WorldType == EWorldType::Game)
					{
						World = Context.World();
						break;
					}
				}
				GEngine->Exec(World, *Wanted, Output);
			}

			OnComplete(JsonResponse(JsonObject([&Wanted, &Output](FPerfJson& Json)
			{
				Json.WriteValue(TEXT("ran"), Wanted);
				Json.WriteValue(TEXT("output"), static_cast<const FString&>(Output));
			})));
			return true;
		})))
	{
		return;
	}
#endif

	// The readout itself, on the same port the numbers are on, and reached by
	// opening the port with nothing after it.
	//
	// A preprocessor rather than a route because root is not a path a route can
	// have: `FHttpPath::IsValidPath` returns false for it and `BindRoute` checks
	// that, so binding "/" takes the whole process down. This runs before the
	// router on every request and passes everything it does not want straight
	// through, which is what leaves /perf where it was.
	//
	// Served off disk rather than compiled in so the page can be edited and
	// reloaded against a running game -- and read per request for the same
	// reason. It is a few kilobytes asked for once per refresh; a cache here
	// would only make editing it pointless.
	PageHandle = Router->RegisterRequestPreprocessor(FHttpRequestHandler::CreateWeakLambda(this,
		[Port](const FHttpServerRequest& Request, const FHttpResultCallback& OnComplete)
		{
			if (!IsLocalHost(Request, Port))
			{
				OnComplete(JsonResponse(JsonError(TEXT("bad host")), EHttpServerResponseCodes::Forbidden));
				return true;
			}

			const FString Path = Request.RelativePath.GetPath();

			if (Path != TEXT("/") && Path != TEXT("/index.html"))
			{
				return false;
			}

			FString Page;
			const TSharedPtr<IPlugin> Plugin = IPluginManager::Get().FindPlugin(TEXT("KBVEPerf"));
			const FString File = Plugin.IsValid()
				? Plugin->GetBaseDir() / TEXT("Web") / TEXT("index.html")
				: FString();

			TUniquePtr<FHttpServerResponse> Response;
			if (!File.IsEmpty() && FFileHelper::LoadFileToString(Page, *File))
			{
				Response = FHttpServerResponse::Create(Page, TEXT("text/html; charset=utf-8"));
			}
			else
			{
				// Said plainly rather than served as a blank page: the JSON is
				// still there, and where the page was looked for is the whole of
				// what went wrong.
				Response = FHttpServerResponse::Create(
					FString::Printf(TEXT("KBVEPerf: no page at %s -- /perf still serves JSON."),
						*File),
					TEXT("text/plain; charset=utf-8"));
			}

			Response->Headers.Add(TEXT("Cache-Control"), { TEXT("no-store") });
			OnComplete(MoveTemp(Response));
			return true;
		}));

	Server.StartAllListeners();
	BoundPort = Port;
	bHttpActive = true;

	Token = FGuid::NewGuid().ToString(EGuidFormats::Digits) + FGuid::NewGuid().ToString(EGuidFormats::Digits);
	if (!FFileHelper::SaveStringToFile(Token, *TokenFile(Port), FFileHelper::EEncodingOptions::ForceUTF8WithoutBOM))
	{
		UE_LOG(LogKBVEPerf, Warning, TEXT("KBVEPerf could not write %s"), *TokenFile(Port));
	}

	// The token stays out of the log, which shipped builds collect.
	UE_LOG(LogKBVEPerf, Log, TEXT("KBVEPerf live at http://127.0.0.1:%d/ (JSON at /perf, token in %s)"),
		BoundPort, *TokenFile(Port));
}

void UKBVEPerfSubsystem::PinListener(int32 Port)
{
	UnpinListener();

	TArray<FString> Overrides;
	GConfig->GetArray(ListenerSection, ListenerKey, Overrides, GEngineIni);
	for (int32 I = Overrides.Num() - 1; I >= 0; --I)
	{
		int32 EntryPort = 0;
		if (FParse::Value(*Overrides[I], TEXT("Port="), EntryPort) && EntryPort == Port)
		{
			ReplacedOverrides.Insert(Overrides[I], 0);
			Overrides.RemoveAt(I);
		}
	}
	Overrides.Add(LoopbackEntry(Port));
	GConfig->SetArray(ListenerSection, ListenerKey, Overrides, GEngineIni);
	PinnedPort = Port;
}

void UKBVEPerfSubsystem::UnpinListener()
{
	if (PinnedPort == 0 || !GConfig)
	{
		return;
	}

	TArray<FString> Overrides;
	GConfig->GetArray(ListenerSection, ListenerKey, Overrides, GEngineIni);
	Overrides.Remove(LoopbackEntry(PinnedPort));
	Overrides.Append(ReplacedOverrides);
	GConfig->SetArray(ListenerSection, ListenerKey, Overrides, GEngineIni);
	ReplacedOverrides.Reset();
	PinnedPort = 0;
}

void UKBVEPerfSubsystem::StopHttp()
{
	if (Router.IsValid() && PageHandle.IsValid())
	{
		Router->UnregisterRequestPreprocessor(PageHandle);
	}
	PageHandle.Reset();

	if (Router.IsValid())
	{
		for (const FHttpRouteHandle& Handle : RouteHandles)
		{
			Router->UnbindRoute(Handle);
		}
	}
	RouteHandles.Reset();
	Router.Reset();
	UnpinListener();

	if (!Token.IsEmpty())
	{
		IFileManager::Get().Delete(*TokenFile(BoundPort), false, false, true);
		Token.Reset();
	}
	BoundPort = 0;
	bHttpActive = false;
}

bool UKBVEPerfSubsystem::Tick(float DeltaSeconds)
{
	CachedFps = DeltaSeconds > 0.0f ? 1.0f / DeltaSeconds : 0.0f;

	{
		FScopeLock Lock(&Mutex);
		const double At = FPlatformTime::Seconds();
		const float Ms = DeltaSeconds * 1000.0f;
		if (FrameMs.Num() < FrameCap)
		{
			FrameMs.Add(Ms);
			FrameAt.Add(At);
		}
		else
		{
			FrameMs[FrameHead] = Ms;
			FrameAt[FrameHead] = At;
			FrameHead = (FrameHead + 1) % FrameCap;
		}
	}
	CachedGameMs = FPlatformTime::ToMilliseconds(GGameThreadTime);
	CachedRenderMs = FPlatformTime::ToMilliseconds(GRenderThreadTime);
	CachedGpuMs = FPlatformTime::ToMilliseconds(RHIGetGPUFrameCycles());
	CachedRhiMs = FPlatformTime::ToMilliseconds(GRHIThreadTime);

	// Retested now that the stat groups are actually collecting: these are
	// filled by the GPU profiler's per-frame draw stats, and whether the Metal
	// RHI feeds them is the question. Zero here means nobody counted, not that
	// nothing was drawn -- so they are only published when they are non-zero.
	CachedDrawCalls = GNumDrawCallsRHI[0];
	CachedPrimitives = GNumPrimitivesDrawnRHI[0];

	if (CVarPerfOverlay.GetValueOnGameThread() != 0 && FKBVEPerf::IsEnabled() && GEngine)
	{
		TArray<TPair<FName, double>> Worst;
		{
			FScopeLock Lock(&Stats->Mutex);
			Worst.Reserve(Stats->Ops.Num());
			for (const TPair<FName, FKBVEPerfOpStat>& Pair : Stats->Ops)
			{
				Worst.Emplace(Pair.Key, Pair.Value.LastMs);
			}
		}
		Worst.Sort([](const TPair<FName, double>& A, const TPair<FName, double>& B) { return A.Value > B.Value; });

		GEngine->AddOnScreenDebugMessage(OverlayKeyBase, 0.0f, FColor::Green,
			FString::Printf(TEXT("[KBVEPerf] fps %.0f | game %.1f draw %.1f gpu %.1f rhi %.1f ms"),
				CachedFps, CachedGameMs, CachedRenderMs, CachedGpuMs, CachedRhiMs));
		const int32 N = FMath::Min(8, Worst.Num());
		for (int32 i = 0; i < N; ++i)
		{
			GEngine->AddOnScreenDebugMessage(OverlayKeyBase + 1 + i, 0.0f, FColor::Yellow,
				FString::Printf(TEXT("  %s %.1fms"), *Worst[i].Key.ToString(), Worst[i].Value));
		}
	}

	return true;
}
