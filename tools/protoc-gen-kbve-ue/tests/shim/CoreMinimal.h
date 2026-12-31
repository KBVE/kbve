// Just enough of Unreal's core for KBVERegistry's decoders, tables and row maps
// to compile and run without an engine. It says nothing about UnrealHeaderTool,
// the real headers or linking.
#pragma once

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <functional>
#include <iterator>
#include <map>
#include <memory>
#include <string>
#include <utility>
#include <vector>

using int32 = int32_t;
using int64 = int64_t;
using uint8 = uint8_t;
using uint32 = uint32_t;
using uint64 = uint64_t;
using TCHAR = char;
using UTF8CHAR = char;

#define TEXT(X) X
#define FORCEINLINE inline
#define USTRUCT(...)
#define UENUM(...)
#define UCLASS(...)
#define UPROPERTY(...)
#define UFUNCTION(...)
#define UMETA(...)
#define GENERATED_BODY()
#define PURE_VIRTUAL(Func, ...) { __VA_ARGS__ }
#define UE_SOURCE_LOCATION 0

#define KBVEREGISTRYCORE_API
#define KBVEITEMDB_API
#define KBVEMAPDB_API
#define KBVENPCDB_API
#define KBVEPROFESSIONDB_API
#define KBVEQUESTDB_API
#define KBVESPELLDB_API

template <typename T>
std::remove_reference_t<T>&& MoveTemp(T&& Value) { return static_cast<std::remove_reference_t<T>&&>(Value); }

struct FMemory
{
	static void Memcpy(void* Out, const void* In, size_t Size) { std::memcpy(Out, In, Size); }
};

struct FChar
{
	static bool IsUpper(TCHAR C) { return C >= 'A' && C <= 'Z'; }
	static TCHAR ToLower(TCHAR C) { return IsUpper(C) ? C + 32 : C; }
};

template <typename T>
struct TArray
{
	std::vector<T> V;

	int32 Num() const { return static_cast<int32>(V.size()); }
	int32 Add(T Value) { V.push_back(std::move(Value)); return Num() - 1; }
	void Reset(int32 = 0) { V.clear(); }
	void Reserve(int32 Size) { V.reserve(Size); }
	void Append(const T* Data, int32 Size) { V.insert(V.end(), Data, Data + Size); }
	const T* GetData() const { return V.data(); }
	T& operator[](int32 I) { return V.at(I); }
	const T& operator[](int32 I) const { return V.at(I); }
	auto begin() { return V.begin(); }
	auto end() { return V.end(); }
	auto begin() const { return V.begin(); }
	auto end() const { return V.end(); }
	bool Contains(const T& Value) const
	{
		for (const T& Each : V) if (Each == Value) return true;
		return false;
	}
	template <typename F>
	TArray FilterByPredicate(F Keep) const
	{
		TArray Out;
		for (const T& Each : V) if (Keep(Each)) Out.Add(Each);
		return Out;
	}
};

template <typename T>
struct TConstArrayView
{
	const T* Data = nullptr;
	int32 Size = 0;

	TConstArrayView() = default;
	TConstArrayView(const T* InData, int32 InSize) : Data(InData), Size(InSize) {}
	TConstArrayView(const TArray<T>& Array) : Data(Array.GetData()), Size(Array.Num()) {}
	int32 Num() const { return Size; }
	const T* GetData() const { return Data; }
	const T& operator[](int32 I) const
	{
		if (I < 0 || I >= Size) std::abort();
		return Data[I];
	}
	TConstArrayView Slice(int32 At, int32 Count) const
	{
		if (At < 0 || Count < 0 || At + Count > Size) std::abort();
		return { Data + At, Count };
	}
};

struct FString
{
	std::string S;

	FString() = default;
	FString(const char* Text) : S(Text) {}
	FString(std::string Text) : S(std::move(Text)) {}
	static FString ConstructFromPtrSize(const char* Text, int32 Size) { return std::string(Text, Size); }
	bool IsEmpty() const { return S.empty(); }
	int32 Len() const { return static_cast<int32>(S.size()); }
	const TCHAR* operator*() const { return S.c_str(); }
	TCHAR operator[](int32 I) const { return S.at(I); }
	void AppendChar(TCHAR C) { S.push_back(C); }
	FString RightChop(int32 Count) const { return S.substr(Count); }
	bool FindLastChar(TCHAR C, int32& Index) const
	{
		const size_t Found = S.rfind(C);
		Index = Found == std::string::npos ? -1 : static_cast<int32>(Found);
		return Index >= 0;
	}
	FString ToLower() const
	{
		FString Out;
		for (TCHAR C : S) Out.AppendChar(FChar::ToLower(C));
		return Out;
	}
	bool operator==(const FString& Other) const { return S == Other.S; }
	bool operator<(const FString& Other) const { return S < Other.S; }
};
inline FString operator+(const FString& A, const char* B) { return A.S + B; }
inline FString operator+(const FString& A, const FString& B) { return A.S + B.S; }
inline FString operator/(const FString& A, const FString& B) { return A.S + "/" + B.S; }

struct FName
{
	std::string S;

	FName() = default;
	explicit FName(const TCHAR* Text) : S(FString(Text).ToLower().S) {}
	bool IsNone() const { return S.empty() || S == "none"; }
	FString ToString() const { return IsNone() ? std::string("None") : S; }
	bool operator==(const FName& Other) const { return S == Other.S; }
	bool operator<(const FName& Other) const { return S < Other.S; }
};

template <typename K, typename V>
struct TPair
{
	K Key;
	V Value;
};

template <typename K, typename V>
struct TMap
{
	std::vector<TPair<K, V>> Pairs;
	std::map<K, size_t> At;

	V& FindOrAdd(const K& Key)
	{
		auto [Found, bNew] = At.try_emplace(Key, Pairs.size());
		if (bNew) Pairs.push_back({ Key, V{} });
		return Pairs[Found->second].Value;
	}
	void Add(K Key, V Value) { FindOrAdd(Key) = std::move(Value); }
	bool Contains(const K& Key) const { return At.count(Key) != 0; }
	const V* Find(const K& Key) const
	{
		auto Found = At.find(Key);
		return Found == At.end() ? nullptr : &Pairs[Found->second].Value;
	}
	int32 Num() const { return static_cast<int32>(Pairs.size()); }
	auto begin() const { return Pairs.begin(); }
	auto end() const { return Pairs.end(); }
};

struct FTimespan
{
	int64 Ticks;
	explicit FTimespan(int64 InTicks) : Ticks(InTicks) {}
};

struct FDateTime
{
	int64 UnixTicks = 0;
	static FDateTime FromUnixTimestamp(int64 Seconds) { return { Seconds * 10000000 }; }
	FDateTime operator+(const FTimespan& Span) const { return { UnixTicks + Span.Ticks }; }
};

struct FLinearColor
{
	float R, G, B, A;
	static const FLinearColor White;
	FLinearColor(float InR, float InG, float InB, float InA) : R(InR), G(InG), B(InB), A(InA) {}
};
inline const FLinearColor FLinearColor::White(1.f, 1.f, 1.f, 1.f);

template <typename T>
struct TSharedPtr
{
	std::shared_ptr<T> P;

	TSharedPtr() = default;
	TSharedPtr(std::nullptr_t) {}
	template <typename U>
	TSharedPtr(const TSharedPtr<U>& Other) : P(Other.P) {}
	bool IsValid() const { return P != nullptr; }
	void Reset() { P.reset(); }
	T& operator*() const { return *P; }
	T* operator->() const { return P.get(); }
};
template <typename T>
struct TSharedRef : TSharedPtr<T> {};
template <typename T>
TSharedRef<T> MakeShared()
{
	TSharedRef<T> Out;
	Out.P = std::make_shared<T>();
	return Out;
}

struct UEnum
{
	std::map<int64, std::string> Names;
	FString GetNameStringByValue(int64 Value) const
	{
		auto Found = Names.find(Value);
		return Found == Names.end() ? FString() : FString(Found->second);
	}
};
template <typename T>
const UEnum* StaticEnum();

struct FShim
{
	inline static std::vector<std::string> Errors;
	inline static std::vector<std::function<void()>> GameThread;
	inline static std::string ContentDir;

	template <typename... A>
	static void Log(const char* Verbosity, const char* Format, A... Args)
	{
		char Line[1024];
		std::snprintf(Line, sizeof(Line), Format, Args...);
		if (std::string(Verbosity) == "Error") Errors.push_back(Line);
	}
	static void Pump()
	{
		for (auto& Each : std::exchange(GameThread, {})) Each();
	}
};
#define DECLARE_LOG_CATEGORY_EXTERN(Name, ...) struct FLogCategory##Name {}
#define DEFINE_LOG_CATEGORY(Name) static_assert(true)
#define UE_LOG(Category, Verbosity, ...) FShim::Log(#Verbosity, __VA_ARGS__)

#define DECLARE_DYNAMIC_MULTICAST_DELEGATE_OneParam(Name, Type, Param) \
	struct Name { std::vector<Type> Fired; void Broadcast(Type Value) { Fired.push_back(Value); } }

struct FSubsystemCollectionBase {};
struct UGameInstanceSubsystem
{
	using Super = UGameInstanceSubsystem;
	virtual ~UGameInstanceSubsystem() = default;
	virtual void Initialize(FSubsystemCollectionBase&) {}
	virtual void Deinitialize() {}
};
template <typename T>
struct TWeakObjectPtr
{
	T* P;
	explicit TWeakObjectPtr(T* In) : P(In) {}
	T* Get() const { return P; }
};

namespace ENamedThreads { enum Type { GameThread }; }
inline void AsyncTask(ENamedThreads::Type, std::function<void()> Task) { FShim::GameThread.push_back(std::move(Task)); }
namespace UE::Tasks
{
	template <typename F>
	void Launch(int, F&& Task) { Task(); }
}

struct FPaths
{
	static FString ProjectContentDir() { return FShim::ContentDir; }
	static bool FileExists(const FString& Path) { return std::ifstream(Path.S).good(); }
};
struct FFileHelper
{
	static bool LoadFileToArray(TArray<uint8>& Out, const TCHAR* Path)
	{
		std::ifstream File(Path, std::ios::binary);
		Out.V.assign(std::istreambuf_iterator<char>(File), {});
		return File.good() || File.eof();
	}
};
