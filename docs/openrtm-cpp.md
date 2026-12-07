# OpenRTM-aist（C++）を rustorb でビルドする：従来型 C++ マッピングの設計

Dec 6, 2026 · @ysuga · #265 の計画、#266 の設計

OpenRTM-aist（C++、[OpenRTM/OpenRTM-aist](https://github.com/OpenRTM/OpenRTM-aist)）は、ビルド時に `-DCORBA=omniORB|TAO|RtORB|ORBexpress` で ORB を選べる。ここに `rustorb` を選択肢として1つ足す（omniORB は既定のまま）。そのために rustorb に要るものと、OpenRTM-aist 側に要る変更をまとめる。調べたのは OpenRTM-aist の a40758c（2026-12-01）の `src/lib/rtm`（ライブラリ本体）と `examples`。

## 結論

- OpenRTM-aist の C++ は **従来型の CORBA C++ マッピング**（OMG C++ Language Mapping 1.3。`_var` / `_ptr`、`String_var`、`RefCountServantBase` など）で書かれている。rustorb の C++ は IDL to C++11 だけなので、**従来型マッピングを別に用意する**。C++11 マッピングとは同じ翻訳単位に入れられない（どちらも `namespace CORBA` を定義する）ので、別のヘッダ群・別のライブラリにする
- 土台は C++11 と同じ C ABI（`rustorb-ffi`）。従来型のランタイムはその上のヘッダ群（`cpp/classic/include/rustorb/classic/...`）で、生成器は rustorb-idl の新しいバックエンド
- 対象は「OpenRTM-aist が使う範囲」から始める（下の洗い出し）。従来型マッピングの全部は目指さない
- OpenRTM-aist 側は、TAO や RtORB と同じ形で `CORBA STREQUAL "rustorb"` と `ORB_IS_RUSTORB` を足す。既存の ORB の分岐の多くは「omniORB 以外」の既定の道を通れるようにし、rustorb 専用の分岐は最小にする

## OpenRTM-aist が使う CORBA の API

`src/lib/rtm` の `.cpp` / `.h`（約 14 万行）を grep で数えた（回数は出現数）。

### 基本の型とオブジェクト参照

| 種類 | 使うもの |
| --- | --- |
| 基本型 | `CORBA::ULong`(217)、`Boolean`(93)、`Long`(78)、`Double`(27)、`ULongLong`(15)、`Octet`(14)、`Char`(12)、`UShort` |
| 文字列 | `CORBA::string_dup`(59)、`String_var`(28)、`string_alloc`、`String_ptr`、`CORBA::string`（`string_free` を含む） |
| 参照 | `CORBA::is_nil`(169)、`Object_var`(63)、`Object_ptr`(47)、`_narrow`(60)、`_duplicate`(78)、`::_nil()`(73)、`CORBA::release`、`_is_equivalent`(39)、`_non_existent`(9) |
| `_var` の操作 | `.in()`(151)、`._retn()`(55)、`.out()`(29)、`.inout()`(14)、`_out` 型(47) |
| 列 | `.length()`(193)、`get_buffer()`(22)、`maximum()`、`replace()` |
| any | `CORBA::Any`(41)、`<<=`(19)、`>>=`(44)、`Any::from_string` などの `from_` / `to_` ヘルパ、`Any_var` |
| 例外 | `CORBA::SystemException`(57)、`COMM_FAILURE`(20)、`TRANSIENT`(12)、`MARSHAL`、`CORBA::Exception`、`_name()`(78)、`.minor()`(12) |

### ORB と POA

| 種類 | 使うもの |
| --- | --- |
| ORB | `ORB_init`、`ORB_var` / `ORB_ptr`、`resolve_initial_references`（`RootPOA`、`omniINSPOA`、`NameService`）、`object_to_string` / `string_to_object`、`run` / `shutdown` / `destroy`、`create_policy`（`PolicyList`） |
| POA | `POA_var` / `POA_ptr`、`activate_object`、`activate_object_with_id`、`servant_to_id`、`servant_to_reference`、`id_to_reference`、`deactivate_object`、`create_POA`、`create_implicit_activation_policy`、`the_POAManager`、例外 `WrongPolicy` / `ServantNotActive` / `ServantAlreadyActive` |
| サーバント | `PortableServer::RefCountServantBase`(27)、`ServantBase`、`_this()`(47)、`_remove_ref`、`_default_POA()`(30 の上書き)、`ObjectId_var`(30)、`string_to_ObjectId` |
| その他 | `CosNaming`（`NamingContext`、`NamingContextExt`、`BindingIterator`、`Name`）、`BiDirPolicy::BidirectionalPolicy`（BiDir GIOP のとき） |

### IDL の機能

OpenRTM-aist の IDL（`src/lib/rtm/idl`：RTC、SDOPackage、DataPort、BasicDataType など）が使うもの：module、struct、enum、union（`SDOPackage::Numeric`、`AllowedValues`）、`sequence<>`（54）、`any`（31）、`wstring` / `wchar`、typedef、exception、interface（属性 33、`in` / `out` / `inout`、oneway）、`#pragma prefix` / `version` / `keylist`。valuetype、配列、`long double`、`fixed`、local interface は使わない。

### ORB 固有の部分

`ORB_IS_OMNIORB` の分岐（27 ファイル）と、`#ifndef ORB_IS_TAO` のように「TAO 以外は omniORB」として書かれた分岐がある。rustorb がそれぞれどの道を通るかを決める。

| 箇所 | 中身 | rustorb |
| --- | --- | --- |
| `CORBA_CdrMemoryStream`（データポートの CDR 直列化） | `#else` は omniORB の `cdrMemoryStream` と、生成コードの `data >>= cdr` / `data <<= cdr` | **rustorb の分岐を足す**。生成器が全部の型に CDR の読み書きを出し、ランタイムがメモリ上の CDR ストリームを持つ（後述） |
| skel wrapper（`utils/rtm-skelwrapper`） | 生成ファイルの名前を ORB ごとに include | rustorb の生成ファイル名の分岐を足す |
| `omniINSPOA`（`Manager.cpp`、`ManagerServant.cpp` の `#ifndef ORB_IS_TAO`） | `corbaloc::host:2810/manager` のためにオブジェクトキーを決めて登録 | 従来型ランタイムが初期参照 `omniINSPOA` を持つ（Python の互換シムと同じ。C ABI にオブジェクトキーを指定した登録を足す）。OpenRTM 側は変えない |
| `CORBA_IORUtil`（`!ORBEXPRESS && !TAO && !RTORB`） | omniORB の内部の `IIOP::unmarshalProfile` などで IOR を解析・書き換え | 初めは他の ORB と同じく対象外（IOR の表示とエンドポイントの書き換えが使えない）。後で rustorb の IOR の API で実装する |
| ショートカット POA（`theShortCutPOA`、`omniPolicy`） | omniORB のローカル呼び出しの最適化 | 使わない（`#ifdef ORB_IS_OMNIORB` なので何もしなくてよい） |
| `COMM_FAILURE_WaitingForReply` の再送 | omniORB のマイナーコード | 使わない（同上） |
| BiDir GIOP の `ManagerForwarder` | omniORB の `_dispatch` と `omniORB::LOCATION_FORWARD` | 初めは対象外。必要なら `ServerReply::location_forward`（#264）を従来型のサーバントからも使えるようにする |
| `RTC.h` などの include | ORB のヘッダ | `<rustorb/classic/CORBA.h>` を足す |
| C++ の版 | TAO は C++17、それ以外は C++11 | rustorb も C++17（ランタイムが C++17 を使う） |

### CDR ストリーム（データポート）

OpenRTM-aist のデータポートは、IDL のデータ型を CDR のバイト列にしてから送る（`CORBA_CdrMemoryStream::serializeCDR` / `deserializeCDR`。ユーザーの IDL の型もここを通る）。このテンプレートはヘッダにあり、ORB ごとに「型をストリームに書く演算子」を呼ぶ。

従来型の生成器は、全部の型について CDR の読み書きの関数を出す（C++11 の生成コードの `rustorb::cdr` の仕組みを流用する）。ランタイムはメモリ上の CDR ストリーム（`rustorb::classic::CdrMemoryStream`：書き込み、読み出し、バイト順、バッファの取得と設定）を持つ。OpenRTM-aist には `ORB_IS_RUSTORB` の分岐を足して、それを呼ぶ。omniORB の `cdrMemoryStream` の名前や API はまねしない。

## rustorb 側の作り

| 場所 | 内容 |
| --- | --- |
| `cpp/classic/include/rustorb/classic/` | 従来型のランタイム（ヘッダ）。`CORBA.h`（基本型、`String_var`、`_var` / `_ptr` / `_out` のテンプレート、列、例外、Object）、`PortableServer.h`（POA、POAManager、ServantBase、RefCountServantBase）、`detail/`（Any と TypeCode、ORB と BiDirPolicy、CDR の読み書きと `CdrMemoryStream`、生成コードが使う呼び出しと振り分けの部品）。CosNaming のスタブは、rustorb-idl に付いてくる `CosNaming.idl`（`rustorb-idl --idl-dir`）から `-bcxx` で作る |
| `crates/rustorb-ffi` | 足りない C ABI を足す（オブジェクトキーを指定した登録など） |
| rustorb-idl | 従来型のバックエンド（rustorb/rustorb-idl、#267） |
| `cpp/classic/tests` | マッピングの単体テストと、生成コード同士の呼び出し |
| `interop/` | omniORB・omniORBpy との相互接続のマトリクスに従来型 C++ を足す。OpenRTM-aist を rustorb でビルドして例を動かすテストを足す |

参照の扱い：`_ptr` は生のポインタ、`_var` が数を持つ（マッピングどおり）。中身は C ABI のハンドル（`rorb_object` など）を1つ持つ C++ のオブジェクトで、`_duplicate` / `CORBA::release` が参照カウントを増減する。サーバントは `RefCountServantBase` の参照カウントで寿命を決め、C ABI のサーバントの関数表（`add_ref` / `remove_ref`）につなぐ。

## OpenRTM-aist 側の変更（フォークで作り、最後に本家へ）

1. `CMakeLists.txt`：`CORBA STREQUAL "rustorb"` の分岐（`find_package(rustorb)`、`ORB_IS_RUSTORB`、IDL コンパイラとフラグ、生成ファイルの名前、C++17）、`OpenRTMConfig_rustorb.cmake.in`
2. `utils/rtm-skelwrapper`：生成ファイルの include の分岐
3. `CORBA_CdrMemoryStream.h/.cpp`：rustorb の CDR ストリームの分岐
4. `RTC.h` ほか：ヘッダの include。`!ORBEXPRESS && !TAO && !RTORB` で omniORB 固有の API を使う箇所に `!RUSTORB` を足す

既存の ORB のコードには手を入れない。

## 進め方

#265 のサブ issue の順に進める。

1. #266 この設計（合意したら実装へ）
2. #267 rustorb-idl の従来型バックエンド
3. #268 従来型ランタイム、テスト、相互接続
4. #269 CDR ストリームと omniINSPOA など OpenRTM が要るもの
5. #270 OpenRTM-aist のフォーク（`rustorb/OpenRTM-aist`）で `-DCORBA=rustorb`、例を動かす（ConsoleIn/Out、SeqIn/Out、SimpleService を rustorb 同士、omniORB の C++、Python と）
6. #271 本家への PR（ysuga の確認と OK の後）

`ext/`（SSL、HTTP、SNMP などのプラグイン）は最初は対象外にし、本体と例が動いてから広げる。

## 状況（2026-12-06）

- ランタイム（`cpp/classic`）とその単体テスト（`cpp/classic/tests/test_runtime.cc`、ctest の `classic_runtime`）がある。CMake の `rustorb` ターゲットとインストールに入る（`#include <rustorb/classic/CORBA.h>`）
- rustorb-idl の `-bcxx`（`<名前>RC.h` / `<名前>RC.cc`）で、OpenRTM-aist の IDL（`src/lib/rtm/idl` の 13 本と `ext` の 9 本）が警告なしでコンパイルできる
- 生成コードの単体テスト（`cpp/classic/tests/test_generated.cc`、ctest の `classic_generated`）がある
- 相互接続のマトリクスに `rustorbcxx`（`interop/impls/rustorbcxx`、基本スイート）がある。CI で omniORB C++・omniORBpy・JacORB・ほかの rustorb の実装と両方向に、GIOP 1.2 と 1.1 で走る
- OpenRTM-aist のフォーク（`rustorb/OpenRTM-aist`、ブランチ `claude/project-thread-y1kz0m`）は `-DCORBA=rustorb -DORB_ROOT=<rustorb のインストール先>` で全体（ライブラリ、openrtmNames、rtcd2、例）がビルドできる（#270）。ConsoleIn/ConsoleOut（データポート）と MyServiceProvider/Consumer（サービスポート）が別プロセスで動き、スレーブのマネージャがマスターを `corbaloc` で見つける（Bi-Directional GIOP の転送も）
- `resolve_initial_references("omniINSPOA")`（#269）：RootPOA の子の POA（USER_ID、POAManager は別）。ここで id を付けて活性化したオブジェクトは、その id を単純なオブジェクトキーとして `corbaloc::host:port/<id>` で届く（`rorb_orb_register_object_key`）。`id_to_reference` などが返す参照もそのキーを持つ
- Bi-Directional GIOP のときのマネージャの転送（OpenRTM-aist の `ManagerForwarder`）は、`rustorb::classic::ForwardingServant`（すべての要求に LOCATION_FORWARD で答える）で書ける。サーバントの操作から `rustorb::classic::LocationForward` を投げても同じ返事になる
- DII と DSI（`CORBA::Request`・`NVList`・`ServerRequest`・`PortableServer::DynamicImplementation`、#287、[dii-dsi.md](dii-dsi.md)）。相互接続のマトリクスに `rustorbcxx-dii` がある
- まだないもの：valuetype、抽象インターフェース、fixed、可変長要素の配列を引数にすること、AMI

## 決めたこと（2026-12-06）

- 生成器のバックエンド名は `-bcxx`、生成ファイルの名前は `<名前>RC.h` / `<名前>RC.cc`

## 決めること

- **`ext/` をいつ対象にするか**：案は本体と例が動いた後
