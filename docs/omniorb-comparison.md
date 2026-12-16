# omniORB との比較（機能と速度）

Nov 26, 2026 · @ysuga · 0.7.1 の後（33fe439 に `interop/bench` を足した時点）。実機（macOS、Apple M5 Max）の結果は 23ae7e3 で測って足した

Nov 28, 2026 更新：[速度の改善](perf-plan.md)（#203）の後に、実機とクラウドで測り直した。結果は「[速度の改善の後（d54349c）](#速度の改善の後d54349c)」にまとめた。下の「まとめ」から先の表は 0.7.1 の時点（改善の前）の値のまま残している。

Dec 2, 2026 更新：Windows の実機（AMD Ryzen 7 260）で rustorb の 6 実装と omniORB・omniORBpy 4.3.4 を測った（#227）。結果は「[Windows での結果](#windows-での結果amd-ryzen-7-26036d91d5)」。

Dec 3, 2026 更新：Linux の実機（Intel Core i7-8700K、仮想マシンではない）で rustorb の 7 実装と omniORB・omniORBpy 4.3.4 を測った（#226）。結果は「[Linux の実機での結果](#linux-の実機での結果intel-core-i7-8700k6c7d807)」。

Dec 12, 2026 更新：Windows の実機で、速度の改善がすべて入った main（9a9cfed、0.9.1）を測り直した（#227）。小さな呼び出しの往復・CPU・4 スレッド・最初の呼び出しが omniORB C++ とほぼ並んだ。結果は「[速度の改善の後（Windows、9a9cfed）](#速度の改善の後windows9a9cfed)」。

rustorb と omniORB（C++ と omniORBpy）を、機能と速度で比べる。速度は、同じ IDL と同じ呼び方のベンチマークを両方の ORB と rustorb の全言語で書き（[interop/bench](../interop/bench/README.md)）、同一プロセス、別プロセス、rustorb と omniORB の相互接続、omniORB どうし、言語ごと、データの大きさ、速い周期、oneway、並行、接続の確立、CPU とメモリを測った。

omniORB はバイナリとしてだけ使った（[clean-room 方針](clean-room-policy.md)）。下の omniORB の機能の欄は、omniORB の公開の文書と、動かして確かめた結果（初期参照の一覧など）による。ソースは読んでいない。

## まとめ

- **小さな呼び出しの往復**（ループバックの TCP、別プロセス）は、omniORB どうし 30 µs に対し rustorb どうし 47 µs（1.6 倍）。rustorb と omniORB を組むと 39 µs 前後で、クライアントとサーバーのどちらの側も rustorb だと 9 µs ほど延びる。p99 も同じ比
- **同一プロセス**では omniORB は呼び出しを直接サーバントに渡し（0.08 µs）、rustorb は同じプロセスでも CDR に組み立てて渡すので 3.3 µs。40 倍の差で、いちばん大きい
- **大きなデータ**（1 MiB の echo）は、omniORBpy どうし 6.3 GB/s、omniORB C++ どうし 1.8 GB/s に対し rustorb どうし 1.0 GB/s。相手を omniORB にすると、rustorb がクライアントのとき 1.3〜3.2 GB/s、サーバーのとき 2.8〜3.0 GB/s で、クライアント側の差が大きい
- **oneway**は、サーバーが rustorb だと毎秒 5.8 万回前後（相手を問わず）、omniORB C++ だと 13〜23 万回。サーバーの 1 回あたりの CPU が 28 µs と 7〜10 µs
- **一つの参照を 4 スレッドから**呼ぶと、omniORB C++ どうしは毎秒 20 万回、rustorb どうしは 2.8 万回（7 倍）。rustorb のクライアントはすべての呼び出しを 1 本の接続に多重化し、omniORB のクライアントは同時の呼び出しごとに接続を開く（omniORB の文書の `oneCallPerConnection`・`maxGIOPConnectionPerServer`）。4 プロセスからでは 13.6 万回と 4.9 万回
- **CPU**は 1 回の ping でクライアント 35 µs・サーバー 41 µs（omniORB は 15 µs・15 µs）。上の差はおもに 1 回あたりのコスト
- **rustorb が速いところ**：プロセスの起動から 1 回目の返事まで（Rust 2.6 ms、omniORB C++ 6.4 ms）、最初の呼び出し（接続の確立込みで 289 µs と 437 µs）、起動時のメモリ（4.6 MiB と 8.2 MiB）。rustorb のクライアントから omniORB C++ に oneway を送ると、omniORB C++ のクライアントより速く送れる（18〜23 万回と 13 万回）
- **言語ごと**：rustorb の C++・Java・C#・C・Python は小さな呼び出しでは Rust とほぼ同じ（Python のサーバーは GIL で遅い）。大きな octet 列は C（1 MiB 185 MB/s）と Ruby（10 MB/s、受け取りが Integer の Array）が遅い。Java はプロセスの起動と最初の呼び出しが遅い（417 ms、6.6 ms）
- **giop:unix** は omniORB C++ では TCP より速い（23 µs）が、rustorb では TCP より遅い（60 µs）

ここまではクラウドの 4 コアの仮想マシンでの数字。実機（MacBook Pro、Apple M5 Max、macOS）で同じベンチを回した結果は「[実機での結果](#実機での結果macosapple-m5-max)」にある。小さな呼び出しの比（rustorb どうしが omniORB C++ どうしの 1.7 倍）と CPU の比はほぼ同じで、大きなデータは順位が入れ替わり（rustorb どうし 8.6 GB/s、omniORB C++ どうし 3.0 GB/s）、4 スレッドの差は 7 倍から 2.2 倍に縮んだ。

差の原因の見立てと改善の候補は「[差の見立てと改善の候補](#差の見立てと改善の候補)」にまとめた。どれもまだ確かめていない見立てで、直すかどうかは別に決める。

## 速度の改善の後（d54349c）

[速度の改善の計画](perf-plan.md)（#203）の段 2〜9（#205〜#209、#211、#212）の後、main の d54349c で、実機（MacBook Pro、Apple M5 Max、macOS 26.5.2）とクラウド（Xeon 4 コアの仮想マシン、Linux）で interop/bench を回し直した。各ケース 2 秒の 3 回の中央値（`get:1048576` の目標の行だけ 5 回）。omniORB は前と同じ 4.3.4（実機は前のビルド、クラウドは配布物からビルドし直したもの）。

### まとめ（改善の後）

- **小さな呼び出しの往復**：実機で rustorb どうし 21.4 → 19.2 µs（omniORB C++ どうし 12.3 µs、1.6 倍）、クラウドで 47 → 41.7 µs（30.4 µs、1.4 倍）。差は縮んだが残っている。1 回あたりの CPU はまだ 2 倍ある。実機（macOS）では rustorb のクライアントは ping 1 回に 2 回のコンテキストスイッチ（omniORB は 1 回）で、クラウド（Linux）では 1.04 回と omniORB と同じ
- **同一プロセス**：実機で 1.29 → 0.29 µs、クラウドで 3.3 → 0.65 µs（#209 で GIOP を通らなくなった）。omniORB C++ の 0.04 µs との差は 30 倍から 7 倍に
- **oneway**：実機で 19 万 → 41 万回/s、クラウドで 5.8 万 → 48 万回/s。クラウドでは omniORB C++ どうし（12 万回）より速くなった。実機の omniORB C++ どうしは 66 万回。omniORB C++ のクライアントから rustorb のサーバーへは実機で 71 万回で、サーバーは omniORB C++ と同じくらい速い
- **一つの参照を 4 スレッドから**：実機で 9.4 万 → 13.2 万回/s、クラウドで 2.8 万 → 13.7 万回/s（#208 で接続を 4 本まで張るようになった）。omniORB C++ どうしは 20.6 万回と 22.3 万回
- **大きなデータ**：1 MiB の echo は、実機で rustorb どうし 8.6 → 12.5 GB/s（omniORB C++ どうし 3.4、omniORBpy どうし 14.3）、クラウドで 1.0 → 3.6 GB/s（3.8 と 6.1）。1 MiB を受け取る `get` は、実機で rustorb どうし 10.3 GB/s、omniORBpy のサーバーから 9.2 GB/s（omniORB のクライアントは 11.7〜11.9 GB/s）
- **CPU**（実機の ping 1 回）：クライアント 12.5 → 9.4 µs、サーバー 12.2 → 9.5 µs（omniORB C++ は 4.0 µs・4.2 µs）
- **rustorb が速いところ**はそのまま：最初の呼び出し（実機 149 µs と 377 µs）、プロセスの起動から終わり（2.8 ms と 5.1 ms）、起動時のメモリ（2.9 MiB と 3.5 MiB）、大きなデータの echo
- **C と Ruby**（クラウド）：1 MiB の echo は C で 296 → 1,745 MB/s、Ruby で 13.5 → 91 MB/s（`Rustorb.octets_as_string` で 1,154 MB/s、[c-ruby-octets.md](c-ruby-octets.md)）

### 改善の前と後（実機、M5 Max）

| ケース | rustorb 前（0.7.1） | rustorb 後 | omniORB C++ |
| --- | ---: | ---: | ---: |
| ping p50（別プロセス） | 21.4 µs | 19.2 µs | 12.3 µs |
| ping p99 | — | 27.4 µs | 18.5 µs |
| CPU / ping（クライアント・サーバー） | 12.5・12.2 µs | 9.4・9.5 µs | 4.0・4.2 µs |
| 同一プロセスの ping | 1.29 µs | 0.29 µs | 0.04 µs |
| oneway（同じ実装どうし） | 19 万回/s | 41.4 万回/s | 66.0 万回/s |
| oneway（omniORB C++ のクライアント → rustorb） | 19 万回/s | 71.2 万回/s | — |
| 一つの参照を 4 スレッドから | 9.4 万回/s | 13.2 万回/s | 20.6 万回/s |
| 4 プロセスから | 10.0 万回/s | 12.4 万回/s | 20.9 万回/s |
| 1 MiB の echo | 8.6 GB/s | 12.5 GB/s | 3.4 GB/s |
| 1 MiB の `get`（omniORBpy のサーバー） | 7.7 GB/s | 9.2 GB/s | 11.9 GB/s（omniORB C++ のクライアント） |
| giop:unix の ping p50 | 15.8 µs | 12.6 µs | 6.1 µs |
| 最初の呼び出し | 136 µs | 149 µs | 377 µs |
| 起動から終わり | 2.7 ms | 2.8 ms | 5.1 ms |
| 起動時のメモリ | 2.8 MiB | 2.9 MiB | 3.5 MiB |

### 改善の前と後（クラウド、Xeon 4 コア）

| ケース | rustorb 前（0.7.1） | rustorb 後 | omniORB C++ |
| --- | ---: | ---: | ---: |
| ping p50（別プロセス） | 47 µs | 41.7 µs | 30.4 µs |
| CPU / ping（クライアント・サーバー） | 35・41 µs | 19.0・27.4 µs | 15.1・15.3 µs |
| 同一プロセスの ping | 3.3 µs | 0.65 µs | 0.06 µs |
| oneway | 5.8 万回/s | 47.6 万回/s | 12.3 万回/s |
| 一つの参照を 4 スレッドから | 2.8 万回/s | 13.7 万回/s | 22.3 万回/s |
| 1 MiB の echo | 1.0 GB/s | 3.6 GB/s | 3.8 GB/s |
| 1 MiB の `get` | — | 3.0 GB/s | 4.9 GB/s |
| 最初の呼び出し | 289 µs | 301 µs | 296 µs |
| 起動から終わり | 2.6 ms | 2.3 ms | 4.6 ms |
| 起動時のメモリ | 4.6 MiB | 4.5 MiB | 8.3 MiB |

クラウドでの、そのほかの結果（同じ実装どうし、TCP。`omniorbcpp→X` は omniORB C++ のクライアントから）：

| 場合 | C | Java | Ruby | omniORB C++ |
| --- | ---: | ---: | ---: | ---: |
| ping p50 | 42.0 µs | 42.8 µs | 75.9 µs | 30.4 µs |
| oneway（omniORB C++ のクライアントから） | 47.0万/s | 47.2万/s | 3.0万/s | 12.3万/s |
| 1 MiB の echo | 1,629 MB/s | 1,312 MB/s | 98 MB/s（String では 1,285） | 3.8 GB/s |
| 起動から終わり | 2.2 ms | 330 ms | 63 ms | 4.4 ms |
| 起動時のメモリ（サーバー） | 6.0 MiB | 108 MiB | 25 MiB | 8.2 MiB |

`giop:unix`（クラウド）：rustorb の ping p50 は 55.6 µs で、TCP（41.7 µs）より遅く、omniORB C++（23.0 µs）の 2.4 倍。oneway は 37.4万/s（omniORB 10.1万/s）、1 MiB の echo は 2,970 MB/s（omniORB 2,650 MB/s）。改善の前と同じく、クラウドでだけ TCP より遅くなる（実機の Mac では TCP より速い）。仮想マシンの事情か、Unix ソケットの経路の調整が TCP より少ないためかは、まだ確かめていない。

### 残っている差

- **小さな呼び出しの 1 回あたりのコスト**：CPU が omniORB の 2 倍ある（クライアントもサーバーも）。macOS では、rustorb のクライアントは ping 1 回に 2 回のコンテキストスイッチ（Linux では 1.04 回、omniORB はどちらも 1 回）で、呼び出し元のスレッドが自分で読む経路（#205・#207）が macOS では Linux ほど効いていない見立て（未確認）。次の手は、macOS での経路を確かめることと、サーバーの 1 要求の経路の CPU（#207 で 3% しか減らなかった）
- **4 スレッド**：上限の 4 本の接続を使い切っても omniORB C++ の 6 割。1 呼び出しのコストが上の分だけ重い
- **大きなデータを受け取るクライアント**：実機で rustorb のクライアントは 1 MiB の `get` 1 回に 11〜12 回のコンテキストスイッチ（omniORB は 1.7 回）。#211 の `SO_RCVLOWAT` の調整は Linux だけなので、macOS ではデータが届くたびに I/O タスクが起きている見立て。macOS でも `SO_RCVLOWAT` を使う（または呼び出し元のスレッドが大きな返事を自分で読む）のが次の手
- **生成コードから直接サーバントを呼ぶ近道**（#210）は rustorb-idl の側の仕事で、まだしていない。同一プロセスの 0.29 µs の残りの大半は引数のマーシャル

## 機能の比較

記号：✅ あり、🟡 一部、❌ なし、？ 確かめていない

| 機能 | rustorb | omniORB C++ | omniORBpy | メモ |
| --- | --- | --- | --- | --- |
| 言語 | Rust、C++、Python、Java、C#、C、Ruby | C++ | Python | rustorb の C++ は IDL to C++11、omniORB は従来の C++ マッピング |
| GIOP 1.0〜1.2、IIOP | ✅ | ✅ | ✅ | |
| SSLIOP | 🟡（rustls、CRL・OCSP なし） | ✅（OpenSSL） | ✅ | |
| `giop:unix` | ✅（Linux・macOS） | ✅ | ✅ | rustorb は omniORB の形を外から測って合わせた |
| HTTP のトランスポート | ❌ | ✅（`libomnihttpTP4` がある） | ？ | |
| ZIOP（圧縮） | ❌ | ✅（`libomniZIOP4` がある） | ？ | |
| 双方向 GIOP | ✅ | ✅ | ✅ | 相互接続を確認済み |
| 同一プロセスの呼び出し | CDR に組み立てて渡す | サーバントを直接呼ぶ | サーバントを直接呼ぶ | 下の「同一プロセス」 |
| クライアントの接続 | 相手ごとに 1 本に多重化 | 同時の呼び出しごとに 1 本（上限あり、文書による） | 同左 | 下の「並行」 |
| サーバーのスレッド | I/O タスク＋アップコールのプール（leader/follower） | 接続ごとのスレッドとプールの切り替え（文書による） | 同左 | |
| メッセージの最大長の既定 | 64 MiB | 2 MB（文書による） | 同左 | ベンチでは両方 64 MiB にした |
| POA（7 種のポリシー、servant manager など） | ✅ | ✅ | ✅ | |
| `POAManagerFactory`（CORBA 3） | ✅ | ❌（初期参照にない） | ❌ | |
| Any・TypeCode | ✅ | ✅ | ✅ | |
| DynAny | ✅（抽象インターフェースを除く） | ✅ | ❌（[dynany.md](dynany.md)） | |
| valuetype、抽象インターフェース | ✅ | ✅ | ✅ | |
| custom valuetype | ✅ | ❌ | ❌ | interop の custom スイートは rustorb と JacORB だけ |
| `long double` | ✅（binary128） | 🟡（x87 の形式で送る） | ？ | [long-double.md](long-double.md) |
| DII / DSI | ✅（全言語） | ✅ | ❌（`_request`・`create_list` がない） | |
| Portable Interceptors（標準の API） | ✅ | ❌（独自のインターセプター） | ❌（独自の `omniORB.interceptors`） | `PICurrent`・`CodecFactory` は初期参照にない（4.3.4 で確認） |
| コールバック型の AMI | ✅（C++、Java、Python、C#、C。Rust は async） | ✅（文書による） | ？ | [ami.md](ami.md) |
| ポーリング型の AMI | ❌ | ✅（文書による） | ？ | |
| 呼び出しのタイムアウト | ✅（標準の `RelativeRoundtripTimeoutPolicy` と omniORB 互換の API） | ✅（独自の API） | ✅（独自の API） | [timeouts.md](timeouts.md) |
| PolicyManager・PolicyCurrent、`SyncScopePolicy` | ✅ | ❌（初期参照にない） | ❌ | |
| ネーミング | ✅（`rustorb-names`、永続化あり） | ✅（omniNames） | ✅ | 相互に置き換えて動くことを確認済み |
| Event / Notification | ❌ | 別のプロジェクト（omniEvents、omniNotify） | 同左 | |
| Interface Repository | ✅（読み取り専用、`rustorb-ifr`。0.10.0 から） | ❌（`NO_RESOURCES`） | ❌ | omniORB のサーバー・クライアントも rustorb-ifr を使える（[interface-repository.md](interface-repository.md)） |
| omniORBpy の API（`omniORB` パッケージ） | ✅（互換パッケージ、[omniorb-compat.md](omniorb-compat.md)） | — | ✅ | OpenRTM-aist-Python がそのまま動く |
| ライセンス | MIT OR Apache-2.0（生成器は GPL） | LGPL（ツールは GPL） | 同左 | |

rustorb の対応状況の詳細は [corba-compliance.md](corba-compliance.md)。

## 測り方

### 環境

開発用のクラウドのサンドボックス（共有の仮想マシン）。実機の結果ではない（実機は「[環境（実機）](#環境実機)」）。

- Intel Xeon Processor @ 2.10GHz、論理 CPU 4、メモリ 16 GiB、Linux 6.18（Ubuntu 24.04）
- rustc 1.97.0（release ビルド）、Python 3.13.18、OpenJDK 25、.NET 8、Ruby 3.3.6、g++ 13
- omniORB 4.3.4 / omniORBpy 4.3.4 を配布物（tar.bz2、sha256 を確認）からビルドして `/opt/omniorb` に入れた
- クライアントとサーバーは同じマシンで、ループバックの TCP（`giop:tcp:127.0.0.1:`）。4 コアを取り合うので、スレッドやプロセスを増やす測り方はコア数で頭打ちになる
- すべての ORB に `-ORBgiopMaxMsgSize 67108864`

各ケースは 0.3 秒の慣らしのあと 2 秒、すべての呼び出しの時間を測る。別プロセスでは、組ごとにサーバーを起動し直してケースごとに新しいクライアントのプロセスで測る。これを 3 回くり返し、表は 3 回の中央値。3 回の幅（最大と最小の差）は、相互接続の 25 組で中央値の 9%（全ケースの中央）で、9 割のケースが 25% 以内だった。4 プロセスと 1 MiB 以上の octet 列はばらつきが大きく、2 倍近く違う回もあったので、1〜2 割の差は差と見ない。CPU 時間はクライアント（何もしないクライアントのプロセスの分を引く）とサーバーの、ケースの間の分を、慣らしを含む呼び出しの数で割った。

### プログラム

全実装が同じ `Bench::Target`（[Bench.idl](../interop/bench/Bench.idl)）を提供し、同じケースを同じ引数と出力で回す。C++ は omniORB 用（従来のマッピング）と rustorb 用（C++11 マッピング）で中身が同じプログラム、Python は一つのスクリプトを両方の ORB で動かす。

| ケース | 1 回の呼び出し |
| --- | --- |
| `ping` | `void ping()` |
| `long` / `string` | `echo_long`、100 文字の `echo_string` |
| `octets:N` | N バイトの `sequence<octet>` を送って同じものを返す（MB/s は往復の合計） |
| `put:N` / `get:N` | N バイトを送って `unsigned long` を返す / N バイトを返す |
| `samples:100` | 100 個の struct（`long`、`double` 3 つ、短い文字列）の列を echo |
| `any` | その struct 1 つを入れた any を echo |
| `oneway` | `oneway post(long)` を 2 秒送り続け、全部届くまで（`take_posted()` で確かめる） |
| `threads:4` | 一つの参照に 4 スレッドから `echo_long` |
| `procs:4` | 4 つのクライアントのプロセスから同時に `echo_long` |
| `first` | 新しいプロセスでの最初の `ping`（接続の確立を含む）。10 プロセスの中央値 |

## 結果

### 同一プロセス

サーバントと呼び出し側が同じ ORB にいるとき（`inproc`）。数字は 1 回の時間の中央値（µs）か毎秒の回数。

| | rustorb (Rust) | rustorb C++ | rustorbpy | rustorb Java | rustorb C# | rustorb C | rustorb Ruby | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ping（µs） | 3.33 | 3.51 | 5.54 | 3.92 | 3.83 | 3.60 | 6.13 | 0.08 | 0.48 |
| echo_long（µs） | 3.50 | 3.58 | 6.26 | 4.16 | 4.07 | 3.85 | 9.65 | 0.09 | 0.59 |
| any（µs） | 9.45 | 10.5 | 66.8 | 13.6 | 11.8 | 9.26 | 35.7 | 0.28 | 1.92 |
| struct 100 個（µs） | 54.3 | 46.4 | 233 | 167 | 56.4 | 71.2 | 2,283 | 4.97 | 46.8 |
| octet 1 KiB（µs） | 3.94 | 4.20 | 7.45 | 5.42 | 5.44 | 13.5 | 241 | 0.48 | 0.64 |
| octet 1 MiB（µs） | 1,361 | 1,439 | 1,140 | 612 | 730 | 10,122 | 206,896 | 744 | 0.64 |
| octet 8 MiB（MB/s） | 1,241 | 1,274 | 1,895 | 2,527 | 1,303 | 188 | 10.2 | 2,833 | — |
| oneway（回/s） | 301,672 | 290,649 | 144,470 | 252,322 | 243,511 | 263,122 | 108,214 | 15,647,345 | 1,305,489 |
| 4 スレッド（回/s） | 558,404 | 561,465 | 17,836 | 516,761 | 481,318 | 516,414 | 13,004 | 1,437,965 | 35,165 |
| CPU / ping（µs） | 3.70 | 3.99 | 6.33 | 7.82 | 4.83 | 4.11 | 7.88 | 0.15 | 0.79 |

- omniORB はサーバントの関数を直接呼ぶ。C++ では `in` の引数を参照で渡すだけで、返り値の octet 列のコピー（1 MiB で 744 µs）だけが残る。omniORBpy は `bytes` をそのまま返すので大きさに関係なく 0.64 µs（MB/s は意味がないので —）
- rustorb は同じプロセスでもリクエストを CDR に組み立て、サーバー側の経路（POA の検索、アップコール）を通すので、最小で 3.3 µs かかる。ソケットは使わない
- rustorb の Rust・C++ では、octet 列が 16 KiB の 6 µs から 256 KiB で 386 µs に跳ぶ。大きな領域の確保（ページの割り当て）が毎回起きていると見ている（未確認）
- C と Ruby の octet 列は大きさに比例して遅い（下の「言語ごと」）

### 別プロセス：同じ実装どうし

| 組 | ping p50（µs） | ping p99（µs） | any（µs） | struct 100（µs） | 1 MiB（MB/s） | 8 MiB（MB/s） | oneway（回/s） | 4 スレッド（回/s） | 4 プロセス（回/s） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 47.3 | 88.2 | 62.7 | 123 | 994 | 844 | 58,518 | 27,698 | 48,949 |
| rustorb C++ | 49.8 | 99.3 | 68.1 | 103 | 946 | 855 | 58,355 | 28,670 | 51,837 |
| rustorbpy | 75.2 | 135 | 173 | 348 | 1,133 | 1,013 | 14,016 | 12,923 | 12,144 |
| rustorb Java | 52.3 | 102 | 68.3 | 250 | 1,423 | 1,428 | 59,847 | 26,586 | 48,326 |
| rustorb C# | 48.5 | 86.4 | 65.5 | 138 | 1,209 | 1,361 | 58,914 | 27,042 | 48,363 |
| rustorb C | 48.0 | 83.2 | 59.6 | 129 | 185 | 176 | 60,434 | 28,074 | 49,223 |
| rustorb Ruby | 80.1 | 150 | 144 | 2,652 | 10.0 | 10.1 | 22,488 | 14,510 | 17,921 |
| omniORB C++ | 30.0 | 62.8 | 39.3 | 57.0 | 1,799 | 1,416 | 134,201 | 201,937 | 135,951 |
| omniORBpy | 35.9 | 76.6 | 53.4 | 167 | 6,323 | 2,999 | 71,287 | 34,574 | 42,571 |

### 相互接続：rustorb と omniORB の組み合わせ

行がクライアント、列がサーバー。対角が同じ実装どうし（omniORB どうしは右下の 4 つ）。

ping の往復（p50、µs）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 47.3 | 47.1 | 69.9 | 39.5 | 44.2 |
| rustorb C++ | 48.3 | 49.8 | 68.3 | 41.6 | 42.4 |
| rustorbpy | 52.3 | 56.6 | 75.2 | 43.4 | 45.3 |
| omniORB C++ | 39.0 | 38.6 | 54.7 | 30.0 | 34.6 |
| omniORBpy | 39.6 | 40.5 | 60.5 | 33.3 | 35.9 |

ping の往復（p99、µs）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 88.2 | 87.3 | 125 | 72.2 | 90.3 |
| rustorb C++ | 108 | 99.3 | 121 | 79.9 | 85.5 |
| rustorbpy | 108 | 104 | 135 | 94.6 | 90.3 |
| omniORB C++ | 76.8 | 77.2 | 108 | 62.8 | 78.7 |
| omniORBpy | 74.0 | 81.8 | 114 | 76.4 | 76.6 |

any の往復（p50、µs）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 62.7 | 62.8 | 117 | 52.1 | 57.9 |
| rustorb C++ | 63.0 | 68.1 | 122 | 53.4 | 58.3 |
| rustorbpy | 107 | 110 | 173 | 96.3 | 105 |
| omniORB C++ | 53.3 | 51.1 | 102 | 39.3 | 48.9 |
| omniORBpy | 54.7 | 57.8 | 114 | 45.9 | 53.4 |

1 MiB の octet 列の echo（MB/s、往復の合計）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 994 | 1,045 | 1,842 | 1,322 | 3,223 |
| rustorb C++ | 957 | 946 | 1,821 | 1,329 | 2,917 |
| rustorbpy | 701 | 667 | 1,133 | 1,282 | 2,756 |
| omniORB C++ | 2,793 | 2,567 | 2,934 | 1,799 | 6,684 |
| omniORBpy | 3,020 | 2,636 | 3,035 | 1,825 | 6,323 |

1 MiB を送るだけ（`put`）／受け取るだけ（`get`）（MB/s）

| クライアント＼サーバー | rustorb (Rust) | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 1,875 ／ 1,800 | 1,662 ／ 1,772 | 2,530 ／ 2,825 | 2,540 ／ 2,809 |
| rustorbpy | 1,960 ／ 1,736 | 1,623 ／ 1,675 | 2,451 ／ 2,232 | 2,393 ／ 2,253 |
| omniORB C++ | 3,300 ／ 2,339 | 3,044 ／ 2,171 | 6,459 ／ 5,649 | 6,027 ／ 5,137 |
| omniORBpy | 3,322 ／ 2,346 | 2,751 ／ 2,157 | 6,363 ／ 5,385 | 5,898 ／ 5,230 |

oneway（毎秒の回数、全部届くまで）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 58,518 | 60,094 | 14,045 | 180,599 | 66,870 |
| rustorb C++ | 58,451 | 58,355 | 14,154 | 211,578 | 78,107 |
| rustorbpy | 60,541 | 61,420 | 14,016 | 234,296 | 74,600 |
| omniORB C++ | 55,838 | 56,995 | 14,184 | 134,201 | 57,965 |
| omniORBpy | 62,297 | 61,992 | 14,249 | 138,908 | 71,287 |

一つの参照を 4 スレッドから（毎秒の回数）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 27,698 | 27,889 | 12,554 | 36,916 | 35,121 |
| rustorb C++ | 28,552 | 28,670 | 12,662 | 36,831 | 37,098 |
| rustorbpy | 25,684 | 25,760 | 12,923 | 34,003 | 34,361 |
| omniORB C++ | 65,236 | 68,412 | 13,659 | 201,937 | 32,604 |
| omniORBpy | 50,422 | 50,128 | 13,419 | 52,538 | 34,574 |

4 プロセスから同時に（毎秒の回数の合計）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 48,949 | 49,941 | 12,805 | 85,205 | 43,596 |
| rustorb C++ | 48,277 | 51,837 | 12,652 | 89,046 | 42,200 |
| rustorbpy | 47,435 | 46,926 | 12,144 | 75,095 | 41,156 |
| omniORB C++ | 81,468 | 76,349 | 13,148 | 135,951 | 36,535 |
| omniORBpy | 74,886 | 75,791 | 12,948 | 104,728 | 42,571 |

- 小さな呼び出しでは、rustorb をクライアントにしてもサーバーにしても omniORB どうしより 9 µs ほど遅く、両側が rustorb だとその合計（17 µs）になる
- rustorbpy のクライアントは rustorb (Rust) のクライアントと同じくらいの速さ（Python の部分は 5 µs ほど）。rustorbpy のサーバーは GIL のためアップコールが 1 本ずつになり、oneway や並行の呼び出しでは毎秒 1.4 万回で頭打ちになる
- 大きなデータは、どのサーバーに対しても rustorb のクライアントが omniORB のクライアントの半分以下。サーバーとしては rustorbpy が rustorb (Rust) より速い（1 MiB で 1.8 GB/s と 1.0 GB/s）ので、Rust のサーバーのスタブかディスパッチに余分なコピーがあると見ている
- omniORB C++ のサーバーは大きな echo では omniORBpy のサーバーより遅い（1.8 GB/s と 6.3 GB/s）。`put` と `get` は速い（6 GB/s）ので、受け取った列を返す側（C++ のサーバントでの `new Octets(v)` のコピー）の分と見ている
- oneway は、rustorb のクライアントから omniORB C++ に送ると 18〜23 万回で、omniORB C++ のクライアント（13 万回）より速い。サーバーが rustorb だと相手を問わず 5.6〜6.2 万回
- 4 スレッドでは、omniORB C++ のクライアントは rustorb のサーバーにも 6.5 万回（rustorb のクライアントの 2.4 倍）出る。クライアントの接続の多重化とサーバーの処理の両方に差がある

### 大きさごと

octet 列の echo の 1 回の時間（p50、µs）と速さ（MB/s）。

| クライアント → サーバー（µs） | 64 B | 1 KiB | 16 KiB | 256 KiB | 1 MiB | 8 MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) → rustorb (Rust) | 48.5 | 49.7 | 132 | 552 | 2,044 | 19,468 |
| omniORB C++ → omniORB C++ | 31.7 | 32.6 | 54.9 | 286 | 1,122 | 11,768 |
| omniORBpy → omniORBpy | 39.3 | 39.2 | 50.3 | 107 | 302 | 5,607 |
| rustorb (Rust) → omniORB C++ | 41.8 | 44.6 | 102 | 405 | 1,482 | 13,436 |
| omniORB C++ → rustorb (Rust) | 39.0 | 40.4 | 89.6 | 197 | 712 | 7,923 |
| rustorb (Rust) → omniORBpy | 43.0 | 45.1 | 88.6 | 177 | 634 | 7,338 |
| omniORBpy → rustorb (Rust) | 41.4 | 42.5 | 89.4 | 174 | 658 | 7,802 |

| クライアント → サーバー（MB/s） | 64 B | 1 KiB | 16 KiB | 256 KiB | 1 MiB | 8 MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) → rustorb (Rust) | 2.50 | 38.6 | 245 | 918 | 994 | 844 |
| omniORB C++ → omniORB C++ | 3.72 | 57.7 | 557 | 1,746 | 1,799 | 1,416 |
| omniORBpy → omniORBpy | 3.01 | 49.3 | 582 | 4,660 | 6,323 | 2,999 |
| rustorb (Rust) → omniORB C++ | 2.86 | 42.9 | 305 | 1,231 | 1,322 | 1,232 |
| omniORB C++ → rustorb (Rust) | 3.23 | 47.5 | 347 | 2,568 | 2,793 | 2,085 |
| rustorb (Rust) → omniORBpy | 2.76 | 41.1 | 351 | 2,863 | 3,223 | 2,249 |
| omniORBpy → rustorb (Rust) | 2.82 | 43.2 | 347 | 2,818 | 3,020 | 2,139 |

- 16 KiB で差が開き始める（rustorb どうし 132 µs、omniORB どうし 55 µs）。16 KiB は 1 回の読み書きでは収まらない大きさで、rustorb の読み込みのバッファ（16 KiB の先読み）と関係がありそう
- 8 MiB では、どの組も 1 MiB より遅くなる

### 言語ごと

rustorb の各言語を、同じ言語どうし、rustorb (Rust) のサーバー、omniORB C++ のサーバーと組んだもの（ping は p50 の µs）。

| 言語 | 同一プロセス ping | 同じ言語どうし ping | → rustorb (Rust) ping | → omniORB C++ ping | omniORB C++ → ping | → rustorb (Rust) 1 MiB（MB/s） | → omniORB C++ 1 MiB（MB/s） | omniORB C++ → 1 MiB（MB/s） | → omniORB C++ 4 スレッド（回/s） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 3.33 | 47.3 | 47.3 | 39.5 | 39.0 | 994 | 1,322 | 2,793 | 36,916 |
| rustorb C++ | 3.51 | 49.8 | 48.3 | 41.6 | 38.6 | 957 | 1,329 | 2,567 | 36,831 |
| rustorbpy | 5.54 | 75.2 | 52.3 | 43.4 | 54.7 | 701 | 1,282 | 2,934 | 34,003 |
| rustorb Java | 3.92 | 52.3 | 49.2 | 42.6 | 35.7 | 865 | 1,170 | 2,520 | 33,285 |
| rustorb C# | 3.83 | 48.5 | 48.4 | 44.5 | 37.9 | 832 | 1,146 | 1,851 | 35,024 |
| rustorb C | 3.60 | 48.0 | 47.1 | 42.3 | 35.2 | 556 | 818 | 278 | 35,344 |
| rustorb Ruby | 6.13 | 80.1 | 52.1 | 43.1 | 71.7 | 79.0 | 81.3 | 11.2 | 18,901 |
| omniORB C++ | 0.08 | 30.0 | 39.0 | 30.0 | 30.0 | 2,793 | 1,799 | 1,799 | 201,937 |
| omniORBpy | 0.48 | 35.9 | 39.6 | 33.3 | 34.6 | 3,020 | 1,825 | 6,684 | 52,538 |

- 小さな呼び出しでは、どの言語もコア（Rust）の速さでほぼ決まる。言語の層の分は Java・C#・C で 1 µs 未満、Python・Ruby で数 µs
- C の octet 列は、受け取り（omniORB C++ → C で 278 MB/s）と同一プロセス（1 MiB で 10 ms）が遅い。生成コードの型記述をたどって 1 要素ずつ読み書きしていると見ている
- Ruby は octet 列を Integer の Array として受け取る（[ruby-binding.md](ruby-binding.md) のマッピング）ので、1 MiB で 0.2 秒かかる。struct の列も遅い（100 個で 2.3 ms）
- Java・C# の大きなデータは、Rust の生成コードより速い場面がある（同一プロセスの 1 MiB で 612 µs と 1,361 µs）。理由は調べていない

### 接続の確立と起動

新しいクライアントのプロセスでの最初の `ping`（接続の確立を含む、10 回の中央値）と、そのプロセスの起動から終わりまで。

| 組 | 最初の呼び出し（µs） | クライアントのプロセス全体（ms） |
| --- | ---: | ---: |
| rustorb (Rust) → rustorb (Rust) | 289 | 2.6 |
| rustorb C++ → rustorb C++ | 372 | 3.1 |
| rustorbpy → rustorbpy | 515 | 45.5 |
| rustorb Java → rustorb Java | 6,650 | 417.1 |
| rustorb C# → rustorb C# | 1,505 | 52.3 |
| rustorb C → rustorb C | 357 | 3.0 |
| rustorb Ruby → rustorb Ruby | 468 | 94.4 |
| omniORB C++ → omniORB C++ | 437 | 6.4 |
| omniORBpy → omniORBpy | 502 | 46.6 |
| rustorb (Rust) → omniORB C++ | 244 | 2.5 |
| omniORB C++ → rustorb (Rust) | 482 | 6.6 |
| rustorbpy → omniORBpy | 374 | 43.9 |
| omniORBpy → rustorbpy | 636 | 45.3 |

- Python のプロセスの 45 ms はほとんどがインタープリターとモジュールの読み込みで、rustorbpy と omniORBpy で同じくらい
- Java の最初の呼び出しの 6.6 ms は、FFM の呼び出しの準備と JIT の前の実行と見ている

### giop:unix

同じ実装どうしの TCP（ループバック）と Unix ドメインソケット。

| 組 | ping tcp（µs） | ping unix | 1 MiB tcp（MB/s） | 1 MiB unix | oneway tcp（回/s） | oneway unix | 4 スレッド tcp | 4 スレッド unix |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 47.3 | 60.4 | 994 | 808 | 58,518 | 69,504 | 27,698 | 32,962 |
| rustorb C++ | 49.8 | 61.1 | 946 | 813 | 58,355 | 70,037 | 28,670 | 31,342 |
| rustorbpy | 75.2 | 90.1 | 1,133 | 998 | 14,016 | 13,431 | 12,923 | 12,527 |
| omniORB C++ | 30.0 | 23.3 | 1,799 | 1,729 | 134,201 | 93,732 | 201,937 | 185,850 |
| omniORBpy | 35.9 | 42.8 | 6,323 | 5,127 | 71,287 | 56,184 | 34,574 | 36,233 |

omniORB C++ の往復は Unix ソケットで TCP より 2 割速くなるが、rustorb は逆に 2〜3 割遅くなる。rustorb の Unix ソケットの経路では、返事をスレッドの上で読む仕組み（[read-ownership.md](read-ownership.md)）が働いていない可能性がある（未確認）。

### CPU とメモリ

1 回あたりの CPU 時間（µs）と、サーバーの常駐メモリ（起動して IOR を出した時点と、全ケースを通しての最大。最大は 8 MiB のケースで決まる）。

| 組 | クライアント CPU / ping | サーバー CPU / ping | クライアント CPU / 1 MiB | サーバー CPU / 1 MiB | クライアント CPU / oneway | サーバー CPU / oneway | サーバー起動時（MiB） | サーバー最大（MiB） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) → rustorb (Rust) | 34.6 | 41.2 | 714 | 1,800 | 2.45 | 28.5 | 4.6 | 44.7 |
| rustorb C++ → rustorb C++ | 37.5 | 44.7 | 781 | 1,893 | 2.49 | 28.5 | 6.9 | 47.0 |
| rustorbpy → rustorbpy | 43.6 | 66.9 | 1,441 | 754 | 2.90 | 125 | 19.8 | 49.4 |
| rustorb Java → rustorb Java | 45.9 | 47.5 | 1,155 | 902 | 5.09 | 28.2 | 103.5 | 583.7 |
| rustorb C# → rustorb C# | 38.0 | 43.6 | 996 | 1,146 | 3.10 | 29.4 | 28.9 | 231.9 |
| rustorb C → rustorb C | 35.3 | 41.1 | 2,168 | 9,512 | 2.36 | 27.3 | 5.9 | 40.2 |
| rustorb Ruby → rustorb Ruby | 40.5 | 68.3 | 25,279 | 180,833 | 5.24 | 78.8 | 25.0 | 236.9 |
| omniORB C++ → omniORB C++ | 14.9 | 15.4 | 321 | 1,056 | 0.60 | 9.78 | 8.2 | 26.2 |
| omniORBpy → omniORBpy | 17.5 | 19.0 | 278 | 262 | 1.03 | 20.1 | 19.8 | 29.2 |
| rustorb (Rust) → omniORB C++ | 28.3 | 23.3 | 657 | 1,140 | 2.54 | 6.91 | 8.2 | 24.3 |
| omniORB C++ → rustorb (Rust) | 20.6 | 35.7 | 305 | 695 | 0.69 | 29.4 | 4.5 | 49.1 |

- ping 1 回の CPU は、rustorb がクライアントで 2.3 倍、サーバーで 2.7 倍。往復の時間の差（17 µs）より CPU の差（46 µs）の方が大きく、スレッドの起こし合い（I/O タスクと呼び出し側・アップコールのスレッドの受け渡し）にかかっていると見ている
- rustorb のサーバーの oneway 1 回は 28 µs で、omniORB C++ の 3 倍。oneway の上限（毎秒 5.8 万回）はこれで決まる
- メモリは、起動時は rustorb (Rust) の方が小さいが、大きなデータを扱ったあとの最大は omniORB の 1.7 倍。Java・C#・Ruby の最大はランタイムのヒープによる

## 実機での結果（macOS、Apple M5 Max）

上と同じプログラムと同じ測り方を、ふだん使っている Mac で回した結果。クラウドの数字と同じ見方で並べ、ちがいを最後にまとめた。Java・C#・C・Ruby は今回は測っていない（下の「環境」）。

### まとめ（実機）

- **小さな呼び出しの往復**は、omniORB どうし 12.5 µs に対し rustorb どうし 21.4 µs（1.7 倍）。rustorb と omniORB を組むと 18 µs 前後で、rustorb の側ごとに 5 µs 前後延びる。どちらもクラウドの 2.2〜2.4 倍速く、比はクラウド（1.6 倍）とほぼ同じ
- **同一プロセス**は rustorb 1.29 µs、omniORB C++ 0.04 µs（30 倍）
- **大きなデータ**（1 MiB の echo）は、クラウドと逆に rustorb どうし（8.6 GB/s）が omniORB C++ どうし（3.0 GB/s）より速い。omniORB C++ のサーバーは 1 MiB の echo 1 回に CPU 490 µs かかり、相手が誰でも 3 GB/s で頭打ち。omniORBpy どうしは 14.3 GB/s でいちばん速く、omniORBpy のサーバーに対しても rustorb のクライアントは 10.1 GB/s と omniORB のクライアント（14.3 GB/s）の 7 割
- **oneway**は、サーバーが rustorb だと毎秒 19 万回前後（相手を問わず）、omniORB C++ だと 29〜65 万回。サーバーの 1 回あたりの CPU が 17 µs と 2〜3 µs
- **一つの参照を 4 スレッドから**は rustorb どうし 9.4 万回、omniORB C++ どうし 20.5 万回（2.2 倍）。コアが多いのでクラウド（7 倍）より差が小さい。4 プロセスからでは 10.0 万回と 21.0 万回
- **CPU**は 1 回の ping でクライアント 12.5 µs・サーバー 12.2 µs（omniORB C++ は 4.1 µs・4.3 µs、3 倍）
- **rustorb が速いところ**はクラウドと同じ：最初の呼び出し（136 µs と 378 µs）、プロセスの起動から終わり（2.7 ms と 5.1 ms）、起動時のメモリ（2.8 MiB と 3.5 MiB）。これに大きなデータ（上）が加わる。一方、クラウドで rustorb のクライアントの方が速かった omniORB C++ への oneway は、この Mac では omniORB C++ のクライアントの半分（33 万回と 65 万回）
- **giop:unix** は、rustorb も omniORB も小さな呼び出しで TCP より速い（rustorb 15.8 µs、omniORB C++ 6.1 µs）。クラウドで rustorb だけ遅くなったのは、この Mac では起きなかった。代わりに 1 MiB の octet 列はどれも TCP の 1〜4 割に落ちる

### 環境（実機）

- MacBook Pro（Mac17,7）、Apple M5 Max（18 コア：Super 6・Performance 12）、メモリ 128 GiB、macOS 26.5.2、AC 電源
- rustc 1.97.0（Homebrew、release ビルド）、Python 3.14.6（Homebrew）、Apple clang 21
- omniORB 4.3.4 / omniORBpy 4.3.4 をクラウドと同じ配布物（tar.bz2、SourceForge の MD5 と一致）からビルドして `~/.local/omniorb-4.3.4` に入れた。omniORBpy は Python 3.14 向け
- クライアントとサーバーは同じマシンで、ループバックの TCP（`giop:tcp:127.0.0.1:`）。ほかの作業はできるだけ止めて回した
- 測ったのは rustorb (Rust)・rustorb C++・rustorbpy・omniORB C++・omniORBpy。Java と .NET はこの Mac に入っておらず、C は CMake がなく、Ruby は macOS 付属の 2.6 で bench.rb が動かない（3.x の文法）ので測っていない
- 各ケース 0.3 秒の慣らしのあと 2 秒、3 回の中央値（クラウドと同じ）。3 回の幅は相互接続の 25 組で中央値の 1.5%（全ケースの中央）、99% のケースが 25% 以内で、クラウドよりずっと揃っている。外れたのは rustorb どうしの最初の呼び出し（幅 57%）と rustorb C++ どうしの 8 MiB（35%）
- CPU 時間とサーバーのメモリは、macOS には `/proc` がないので `ps` で取った（CPU は 10 ms 単位、メモリは起動時の常駐だけで最大は取れない）。CPU の表はケースを ping・1 MiB・any・oneway に絞って全組を回し直した値

### 同一プロセス（実機）

| | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| ping（µs） | 1.29 | 1.29 | 2.00 | 0.04 | 0.17 |
| echo_long（µs） | 1.33 | 1.33 | 2.17 | 0.04 | 0.21 |
| any（µs） | 3.71 | 4.08 | 22.7 | 0.12 | 0.92 |
| struct 100 個（µs） | 18.8 | 18.8 | 86.4 | 1.71 | 25.4 |
| octet 1 KiB（µs） | 1.58 | 1.67 | 2.63 | 0.38 | 0.25 |
| octet 1 MiB（µs） | 106 | 126 | 115 | 326 | 0.25 |
| octet 8 MiB（MB/s） | 22,239 | 20,268 | 19,308 | 6,433 | — |
| oneway（回/s） | 821,803 | 827,315 | 494,652 | 66,334,581 | 4,572,551 |
| 4 スレッド（回/s） | 375,542 | 412,305 | 83,822 | 3,618,251 | 362,238 |
| CPU / ping（µs） | 1.31 | 1.34 | 2.13 | 0.04 | 0.23 |

- omniORB C++ の 1 MiB の echo（326 µs）は、返り値の列のコピーの分。この Mac ではこのコピーが rustorb の 1 回（106 µs）より遅い。rustorb の 256 KiB 以上の跳ね上がり（クラウドで 386 µs）は、この Mac では見えない（256 KiB で 26 µs）

### 別プロセス：同じ実装どうし（実機）

| 組 | ping p50（µs） | ping p99（µs） | any（µs） | struct 100（µs） | 1 MiB（MB/s） | 8 MiB（MB/s） | oneway（回/s） | 4 スレッド（回/s） | 4 プロセス（回/s） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 21.4 | 28.4 | 26.5 | 47.6 | 8,635 | 7,007 | 192,050 | 93,912 | 100,175 |
| rustorb C++ | 21.9 | 30.3 | 27.4 | 48.0 | 8,336 | 6,079 | 187,972 | 91,836 | 99,480 |
| rustorbpy | 29.8 | 36.7 | 56.2 | 123 | 8,792 | 8,652 | 82,858 | 71,133 | 69,483 |
| omniORB C++ | 12.5 | 18.8 | 14.9 | 22.3 | 3,026 | 2,974 | 654,499 | 204,560 | 209,580 |
| omniORBpy | 13.5 | 19.3 | 16.5 | 87.4 | 14,320 | 15,814 | 571,422 | 145,407 | 151,101 |

### 相互接続（実機）

行がクライアント、列がサーバー。

ping の往復（p50、µs）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 21.4 | 21.2 | 29.1 | 17.7 | 18.7 |
| rustorb C++ | 21.5 | 21.9 | 29.1 | 18.0 | 18.9 |
| rustorbpy | 22.4 | 22.7 | 29.8 | 19.4 | 20.2 |
| omniORB C++ | 18.1 | 18.0 | 25.7 | 12.5 | 13.2 |
| omniORBpy | 18.4 | 18.5 | 25.4 | 13.3 | 13.5 |

ping の往復（p99、µs）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 28.4 | 28.1 | 35.6 | 26.8 | 26.4 |
| rustorb C++ | 28.2 | 30.3 | 35.5 | 26.2 | 26.5 |
| rustorbpy | 28.9 | 29.4 | 36.7 | 26.8 | 27.5 |
| omniORB C++ | 24.6 | 24.5 | 35.7 | 18.8 | 19.3 |
| omniORBpy | 24.9 | 25.0 | 34.7 | 19.1 | 19.3 |

any の往復（p50、µs）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 26.5 | 26.8 | 43.1 | 22.2 | 23.5 |
| rustorb C++ | 26.7 | 27.4 | 43.0 | 22.5 | 23.8 |
| rustorbpy | 46.3 | 46.2 | 56.2 | 39.3 | 41.2 |
| omniORB C++ | 20.8 | 21.3 | 39.7 | 14.9 | 16.5 |
| omniORBpy | 22.5 | 22.5 | 39.6 | 17.0 | 16.5 |

1 MiB の octet 列の echo（MB/s、往復の合計）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 8,635 | 8,379 | 8,813 | 3,055 | 10,119 |
| rustorb C++ | 8,518 | 8,336 | 8,640 | 3,062 | 9,935 |
| rustorbpy | 8,555 | 8,306 | 8,792 | 2,967 | 10,052 |
| omniORB C++ | 9,497 | 9,102 | 9,800 | 3,026 | 14,374 |
| omniORBpy | 9,441 | 8,939 | 9,798 | 3,342 | 14,320 |

1 MiB を送るだけ（`put`）／受け取るだけ（`get`）（MB/s）

| クライアント＼サーバー | rustorb (Rust) | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 8,312 ／ 7,709 | 7,904 ／ 7,296 | 10,181 ／ 7,726 | 10,129 ／ 7,808 |
| rustorbpy | 8,145 ／ 7,686 | 7,703 ／ 7,114 | 10,094 ／ 7,712 | 10,119 ／ 7,739 |
| omniORB C++ | 8,386 ／ 9,723 | 7,942 ／ 8,994 | 13,726 ／ 11,889 | 13,544 ／ 11,833 |
| omniORBpy | 8,220 ／ 9,631 | 7,850 ／ 8,929 | 13,270 ／ 11,825 | 12,989 ／ 11,625 |

oneway（毎秒の回数、全部届くまで）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 192,050 | 191,639 | 84,582 | 327,536 | 398,386 |
| rustorb C++ | 193,840 | 187,972 | 84,192 | 321,054 | 394,874 |
| rustorbpy | 189,592 | 187,786 | 82,858 | 288,935 | 304,009 |
| omniORB C++ | 194,789 | 191,938 | 85,004 | 654,499 | 561,015 |
| omniORBpy | 191,428 | 190,780 | 85,492 | 579,985 | 571,422 |

一つの参照を 4 スレッドから（毎秒の回数）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 93,912 | 91,342 | 72,382 | 114,952 | 110,136 |
| rustorb C++ | 93,342 | 91,836 | 73,610 | 115,148 | 111,531 |
| rustorbpy | 89,995 | 88,800 | 71,133 | 110,078 | 106,610 |
| omniORB C++ | 146,510 | 146,864 | 79,374 | 204,560 | 147,081 |
| omniORBpy | 138,533 | 137,550 | 81,885 | 186,533 | 145,407 |

4 プロセスから同時に（毎秒の回数の合計）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 100,175 | 99,923 | 70,723 | 143,723 | 120,004 |
| rustorb C++ | 100,718 | 99,480 | 71,089 | 143,258 | 121,291 |
| rustorbpy | 98,346 | 96,860 | 69,483 | 137,198 | 117,824 |
| omniORB C++ | 146,622 | 146,454 | 81,030 | 209,580 | 149,168 |
| omniORBpy | 143,359 | 144,420 | 84,097 | 201,030 | 151,101 |

- 小さな呼び出しでは、rustorb の側ごとに 5 µs 前後延びる（クラウドでは 9 µs）。比はクラウドとほぼ同じ
- 大きなデータは、サーバーで速さが決まる。omniORB C++ のサーバーは相手を問わず 3 GB/s、rustorb と rustorbpy のサーバーは 8〜10 GB/s、omniORBpy のサーバーは 10〜14 GB/s。`put` は omniORB C++ のサーバーでも速い（10〜14 GB/s）ので、omniORB C++ の遅さは echo で列を返すときのコピー（同一プロセスの 326 µs と同じもの）と見ている
- クライアントとしては、rustorb は omniORB の 6〜7 割（omniORBpy のサーバーに 10.1 GB/s と 14.3 GB/s、`get` で 7.7 GB/s と 11.8 GB/s）。クラウドの「半分以下」より差は小さい
- oneway は、rustorb のサーバーが相手を問わず 19 万回で頭打ち。rustorb のクライアントから omniORB C++ へは 33 万回で、omniORB C++ のクライアント（65 万回）の半分。クラウドでは rustorb のクライアントの方が速かったが、この Mac では逆になった
- 4 スレッド・4 プロセスでは、omniORB C++ のクライアントは rustorb のサーバーに 14.7 万回出る。rustorb のクライアントは omniORB C++ のサーバーに 11.5 万回（4 スレッド）と 14.4 万回（4 プロセス）で、1 本の接続への多重化の差はクラウドより小さい

### 大きさごと（実機）

| クライアント → サーバー（µs） | 64 B | 1 KiB | 16 KiB | 256 KiB | 1 MiB | 8 MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) → rustorb (Rust) | 22.0 | 22.6 | 46.3 | 102 | 242 | 1,818 |
| omniORB C++ → omniORB C++ | 13.0 | 13.5 | 25.5 | 160 | 699 | 5,636 |
| omniORBpy → omniORBpy | 13.8 | 14.3 | 20.9 | 59.4 | 146 | 1,059 |
| rustorb (Rust) → omniORB C++ | 18.7 | 19.8 | 40.8 | 168 | 702 | 5,433 |
| omniORB C++ → rustorb (Rust) | 18.2 | 19.0 | 35.4 | 82.5 | 220 | 1,533 |
| rustorb (Rust) → omniORBpy | 19.6 | 20.3 | 37.1 | 82.4 | 207 | 1,318 |
| omniORBpy → rustorb (Rust) | 18.7 | 18.9 | 35.6 | 81.9 | 222 | 1,552 |

| クライアント → サーバー（MB/s） | 64 B | 1 KiB | 16 KiB | 256 KiB | 1 MiB | 8 MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) → rustorb (Rust) | 5.79 | 90.2 | 700 | 5,118 | 8,635 | 7,007 |
| omniORB C++ → omniORB C++ | 9.59 | 151 | 1,261 | 3,262 | 3,026 | 2,974 |
| omniORBpy → omniORBpy | 9.18 | 142 | 1,503 | 8,822 | 14,320 | 15,814 |
| rustorb (Rust) → omniORB C++ | 6.64 | 102 | 795 | 3,122 | 3,055 | 3,085 |
| omniORB C++ → rustorb (Rust) | 6.95 | 107 | 903 | 6,370 | 9,497 | 8,711 |
| rustorb (Rust) → omniORBpy | 6.43 | 98.8 | 873 | 6,449 | 10,119 | 12,727 |
| omniORBpy → rustorb (Rust) | 6.78 | 107 | 896 | 6,376 | 9,441 | 8,532 |

- 小さい側の差（64 B で 22 µs と 13 µs）は ping と同じ。256 KiB 以上では rustorb どうしの方が omniORB C++ どうしより速い（omniORB C++ のサーバーのコピーのため）
- クラウドで見えた「16 KiB で差が開き始める」は、この Mac では 16 KiB で 46 µs と 26 µs（1.8 倍）で、小さな呼び出しの比と変わらない

### 接続の確立と起動（実機）

新しいクライアントのプロセスでの最初の `ping`（接続の確立を含む、10 回の中央値）と、そのプロセスの起動から終わりまで（相互接続の実行の値）。

| 組 | 最初の呼び出し（µs） | クライアントのプロセス全体（ms） |
| --- | ---: | ---: |
| rustorb (Rust) → rustorb (Rust) | 136 | 2.7 |
| rustorb C++ → rustorb C++ | 154 | 4.1 |
| rustorbpy → rustorbpy | 295 | 38.7 |
| omniORB C++ → omniORB C++ | 378 | 5.1 |
| omniORBpy → omniORBpy | 387 | 29.1 |
| rustorb (Rust) → omniORB C++ | 123 | 2.7 |
| omniORB C++ → rustorb (Rust) | 396 | 5.2 |
| rustorbpy → omniORBpy | 270 | 38.4 |
| omniORBpy → rustorbpy | 460 | 29.3 |

- 同じ組だけを別に回した実行では rustorb どうしの最初の呼び出しが 218 µs で、ばらつきが大きい（ほかの組は 1 割以内）。どちらでも omniORB どうし（378〜462 µs）より速い
- Python のプロセスは rustorbpy が 39 ms、omniORBpy が 29 ms

### giop:unix（実機）

| 組 | ping tcp（µs） | ping unix | 1 MiB tcp（MB/s） | 1 MiB unix | oneway tcp（回/s） | oneway unix | 4 スレッド tcp | 4 スレッド unix |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 21.4 | 15.8 | 8,635 | 862 | 192,050 | 188,480 | 93,912 | 118,684 |
| rustorb C++ | 21.9 | 16.0 | 8,336 | 871 | 187,972 | 190,723 | 91,836 | 118,471 |
| rustorbpy | 29.8 | 21.0 | 8,792 | 859 | 82,858 | 83,834 | 71,133 | 77,869 |
| omniORB C++ | 12.5 | 6.12 | 3,026 | 1,332 | 654,499 | 1,949,592 | 204,560 | 281,241 |
| omniORBpy | 13.5 | 7.37 | 14,320 | 1,642 | 571,422 | 567,547 | 145,407 | 129,169 |

- 小さな呼び出しは、どの実装も Unix ソケットで TCP より 2〜5 割短い。クラウドで rustorb だけが遅くなったのは、仮想マシンの事情だった可能性がある（未確認）
- 1 MiB の octet 列は、どの実装も Unix ソケットで大きく落ちる（rustorb 0.86 GB/s、omniORB C++ 1.3 GB/s）。macOS の Unix ソケットの送受信のバッファが小さいためと見ている（未確認）
- omniORB C++ の oneway は Unix ソケットで毎秒 195 万回まで上がる

### CPU とメモリ（実機）

1 回あたりの CPU 時間（µs）と、サーバーの起動時の常駐メモリ（`ps` の RSS）。

| 組 | クライアント CPU / ping | サーバー CPU / ping | クライアント CPU / 1 MiB | サーバー CPU / 1 MiB | クライアント CPU / oneway | サーバー CPU / oneway | サーバー起動時（MiB） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) → rustorb (Rust) | 12.5 | 12.2 | 204 | 215 | 1.81 | 17.2 | 2.8 |
| rustorb C++ → rustorb C++ | 12.8 | 12.5 | 206 | 218 | 1.38 | 17.1 | 7.7 |
| rustorbpy → rustorbpy | 15.7 | 18.5 | 206 | 211 | 2.30 | 29.4 | 26.9 |
| omniORB C++ → omniORB C++ | 4.08 | 4.27 | 171 | 493 | 1.52 | 2.05 | 3.5 |
| omniORBpy → omniORBpy | 4.95 | 4.88 | 123 | 120 | 1.03 | 3.24 | 21.4 |
| rustorb (Rust) → omniORB C++ | 11.9 | 4.55 | 287 | 490 | 4.25 | 3.27 | 3.5 |
| omniORB C++ → rustorb (Rust) | 4.68 | 10.6 | 118 | 234 | 1.46 | 17.7 | 2.8 |

- ping 1 回の CPU は、rustorb がクライアントで 3.1 倍、サーバーで 2.9 倍（クラウドでは 2.3 倍と 2.7 倍）。往復の時間の差（9 µs）より CPU の差（16 µs）の方が大きいのはクラウドと同じ
- rustorb のサーバーの oneway 1 回は 17 µs で、omniORB C++ の 8 倍。oneway の上限（毎秒 19 万回）はこれで決まる
- omniORB C++ のサーバーの 1 MiB の echo は 490 µs で、rustorb のサーバー（215 µs）の 2.3 倍

### クラウドとのちがい

| 項目 | クラウド（Xeon 4 コア、Linux） | 実機（M5 Max、macOS） |
| --- | --- | --- |
| ping p50、rustorb どうし／omniORB C++ どうし | 47.3 µs ／ 30.0 µs（1.6 倍） | 21.4 µs ／ 12.5 µs（1.7 倍） |
| 同一プロセスの ping | 3.33 µs ／ 0.08 µs | 1.29 µs ／ 0.04 µs |
| 1 MiB の echo、rustorb どうし／omniORB C++ どうし | 994 ／ 1,799 MB/s（omniORB が速い） | 8,635 ／ 3,026 MB/s（rustorb が速い） |
| oneway、rustorb どうし／omniORB C++ どうし | 5.9 万／13.4 万回 | 19.2 万／65.4 万回 |
| 4 スレッド、rustorb どうし／omniORB C++ どうし | 2.8 万／20.2 万回（7 倍） | 9.4 万／20.5 万回（2.2 倍） |
| CPU / ping（クライアント・サーバー）、rustorb／omniORB C++ | 35・41 ／ 15・15 µs | 12.5・12.2 ／ 4.1・4.3 µs |
| giop:unix の ping、rustorb | TCP より遅い（60 µs） | TCP より速い（15.8 µs） |

- 小さな呼び出しの比（1.6〜1.7 倍）と CPU の比（2〜3 倍）は、マシンが変わってもほぼ同じで、rustorb の 1 回あたりのコストの差と見てよさそう
- 大きなデータの順位は入れ替わった。rustorb のクライアント・サーバーの大きなデータの扱い（クラウドで半分以下）は、この Mac ではメモリの帯域が十分にあって目立たないと見ている（未確認）。omniORB C++ の echo のコピーはこの Mac の方が相対的に重い
- 4 スレッドの差は、クラウドではコア数（4）で頭打ちになっていた分が大きかった。「差の見立て」の表の 1 本の接続への多重化は、この Mac でも 2.2 倍の差として残る

## Windows での結果（AMD Ryzen 7 260、36d91d5）

[#227](https://github.com/rustorb/rustorb/issues/227)。速度の改善（#203）の後の main（36d91d5）を、Windows の実機で回した。omniORB・omniORBpy 4.3.4 も同じマシンで配布物から MSVC でビルドして比べた。Windows の I/O は tokio・mio の IOCP（AFD）で、epoll・kqueue とは経路がちがう。[perf-plan.md](perf-plan.md) の段 2 の「呼び出し元のスレッドが自分で読む経路」は Windows には入れていないので、rustorb の数字は Windows の今の経路のもの。

この後、#229（PR #230）で最初の呼び出しが 1.7 → 0.6 ms に、#231（PR #232）で Windows でも呼び出し元のスレッドが自分で読むようになり、rustorb どうしの ping が 33.3 → 22.4 µs、CPU / ping が 23.4・23.9 → 13.0・13.7 µs、4 スレッドが 9.2 万 → 12.6 万回/s になった（同じマシン、[read-ownership.md](read-ownership.md#windows231)）。下の表は 36d91d5 の値のまま。

### まとめ（Windows）

- **小さな呼び出しの往復**：ping p50 は omniORB C++ どうし 20.6 µs、rustorb どうし 33.0 µs（1.6 倍）。Mac（1.6 倍）・クラウド（1.4 倍）と同じ比。rustorb と omniORB を組むと 30〜35 µs で、rustorb の側があると omniORB どうしより 10 µs 以上延びる
- **CPU**：ping 1 回でクライアント 22.0 µs・サーバー 22.5 µs（omniORB C++ は 9.7 µs・13.4 µs、2.3 倍と 1.7 倍）。比はほかのマシンとほぼ同じ
- **同一プロセス**の ping は rustorb 0.55 µs、omniORB C++ 0.06 µs（9 倍。Mac は 7 倍）
- **oneway** は、Windows ではどの組も毎秒 12〜19 万回に収まる。omniORB C++ どうし 16.3 万回、rustorb どうし 16.7 万回で差がなく、omniORB C++ のクライアントから rustorb のサーバーへは 19.3 万回でいちばん速い。サーバーの 1 回の CPU は rustorb 10.9 µs、omniORB C++ 3.1 µs で 3.5 倍あるが、上限はサーバーの CPU ではなくループバックの送受信で決まっている。Mac・クラウドでの 40 万回台に届かないのは omniORB も同じで、Windows の事情
- **一つの参照を 4 スレッドから**：omniORB C++ どうし 14.4 万回、rustorb どうし 9.1 万回（1.6 倍）。omniORB C++ のクライアントから rustorb のサーバーへは 11.5 万回
- **大きなデータ**は rustorb の方がずっと速い。1 MiB の echo は rustorb どうし 1.80 GB/s、omniORB C++ どうし 0.19 GB/s、omniORBpy どうし 0.17 GB/s。`get` は 2.09 GB/s と 1.31 GB/s。omniORB のクライアントの `put` は 0.2〜0.9 GB/s。Windows では omniORB も大きなデータで大きく落ちる（Mac では omniORBpy が 14 GB/s）
- **最初の呼び出し**は rustorb のクライアントだけが遅い：rustorb 1.7〜2.0 ms、omniORB のクライアント 0.6〜0.8 ms（サーバーは rustorb でも omniORB でも同じ）。Mac・クラウドでは rustorb の方が速かったので、Windows で rustorb のクライアントの接続の経路に何かある。プロセスの起動から終わりまでは rustorb 10.1 ms、omniORB C++ 11.2 ms でほぼ同じ（Windows のプロセスの起動の分が大きい）
- **メモリ**：サーバーの起動時のワーキングセットは rustorb 6.1 MiB、omniORB C++ 7.0 MiB、omniORBpy 17.0 MiB、rustorbpy 17.9 MiB
- **言語ごと**：rustorb の C++・Java・C#・C は小さな呼び出しで Rust とほぼ同じ（33〜34 µs、Java のクライアントだけ 42〜46 µs）。Python のサーバーは 43〜67 µs、oneway 4.5 万回。Java の最初の呼び出しは 15 ms、プロセスは 281 ms

### 環境（Windows）

- ASUS TUF Gaming TM500MH、AMD Ryzen 7 260（8 コア 16 スレッド）、メモリ 31 GiB、Windows 11 Pro（26300）、電源プランは「バランス」
- rustc 1.100.1（x86_64-pc-windows-msvc、release ビルド）、Visual Studio 2022 Build Tools（MSVC 14.44）、Python 3.12.10、Temurin JDK 25、.NET 8 SDK、CMake
- omniORB 4.3.4 / omniORBpy 4.3.4 は SourceForge の配布物（tar.bz2、MD5 が SourceForge の値と一致）を、README.win32.txt の手順どおり Cygwin の GNU make と MSVC（`platform = x86_win32_vs_17`、64 ビット）でビルドした。omniORBpy は Python 3.12 向け。ソースは読んでいない
- クライアントとサーバーは同じマシンで、ループバックの TCP（`giop:tcp:127.0.0.1:`）。ほかのベンチは回さず、ほかの作業もできるだけ止めた
- 測ったのは rustorb の Rust・C++・Python・Java・C#・C、omniORB C++、omniORBpy。Ruby のバインディングは Windows でビルドしていない（CI も Linux と macOS だけ）
- 各ケース 0.3 秒の慣らしのあと 2 秒、3 回の中央値。失敗はなかった
- CPU 時間は `GetProcessTimes`、メモリはワーキングセット（とその最大）。1 回あたりのコンテキストスイッチは、プロセスごとの安い数え方がないので取っていない。`giop:unix` は対象外
- ベンチのプログラムの時間は Windows では 0.1 µs 単位。同一プロセスの小さな値は丸まるので、下の同一プロセスの ping は 1 秒あたりの回数から出した

### 同一プロセス（Windows）

| | rustorb (Rust) | rustorb C++ | rustorbpy | Java | C# | C | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ping（µs、回数から） | 0.55 | 0.66 | 2.11 | 0.91 | 0.76 | 0.68 | 0.064 | 0.43 |
| any（µs） | 4.40 | 5.20 | 37.5 | 5.50 | 5.40 | 4.40 | 0.30 | 1.50 |
| struct 100 個（µs） | 33.2 | 29.7 | 156 | 37.7 | 35.7 | 49.5 | 3.10 | 37.3 |
| octet 256 KiB（µs） | 10.8 | 38.8 | 51.8 | 34.0 | 105 | 23.7 | 98.1 | 0.50 |
| octet 1 MiB（µs） | 471 | 790 | 1,268 | 461 | 466 | 528 | 486 | 0.50 |
| octet 8 MiB（MB/s） | 9,983 | 3,388 | 3,216 | 5,905 | 5,238 | 6,538 | 4,466 | — |
| oneway（回/s） | 1,874,742 | 1,621,699 | 426,815 | 1,172,684 | 1,338,965 | 1,423,720 | 35,862,510 | 1,915,281 |
| 4 スレッド（回/s） | 2,061,594 | 1,986,736 | 121,474 | 1,894,003 | 1,968,331 | 2,205,445 | 2,398,836 | 222,284 |
| CPU / ping（µs） | 0.55 | 0.66 | 2.23 | 1.34 | 0.85 | 0.69 | 0.06 | 0.47 |

- 4 スレッドでは rustorb (Rust) と C が omniORB C++ に近い（206 万回と 240 万回）
- 1 MiB の echo は rustorb (Rust) 471 µs、omniORB C++ 486 µs で同じくらい。どちらも 256 KiB からの跳ね上がりが大きく（Mac では rustorb 106 µs）、1 MiB の領域の確保と最初の書き込み（ページの割り当て）が Windows で重いと見ている（未確認）

### 別プロセス：同じ実装どうし（Windows）

| 組 | ping p50（µs） | ping p99（µs） | any（µs） | struct 100（µs） | 1 MiB（MB/s） | 8 MiB（MB/s） | oneway（回/s） | 4 スレッド（回/s） | 4 プロセス（回/s） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 33.0 | 49.9 | 51.3 | 85.3 | 1,801 | 2,515 | 166,632 | 91,417 | 91,962 |
| rustorb C++ | 33.6 | 54.5 | 53.6 | 82.7 | 932 | 1,324 | 166,424 | 89,362 | 88,731 |
| rustorbpy | 44.9 | 78.5 | 132 | 242 | 1,020 | 1,535 | 45,267 | 36,148 | 36,473 |
| Java | 41.8 | 66.5 | 55.2 | 93.4 | 1,200 | 1,594 | 158,541 | 88,631 | 78,095 |
| C# | 32.9 | 54.0 | 54.5 | 89.1 | 1,095 | 1,424 | 160,476 | 88,950 | 81,335 |
| C | 33.3 | 51.2 | 51.5 | 105 | 1,207 | 1,530 | 164,685 | 88,658 | 87,598 |
| omniORB C++ | 20.6 | 32.6 | 26.0 | 36.6 | 188 | 391 | 162,674 | 143,506 | 145,182 |
| omniORBpy | 22.2 | 34.9 | 31.8 | 115 | 165 | 484 | 158,250 | 111,563 | 111,235 |

（Java・C#・C の行は rustorb の 6 実装の全 36 組の実行から、ほかは omniORB を入れた実行から。両方にある rustorb どうしの値は 3% 以内で一致した）

### 相互接続（Windows）

行がクライアント、列がサーバー。

ping の往復（p50、µs）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 33.0 | 33.0 | 43.0 | 30.1 | 35.1 |
| rustorb C++ | 33.1 | 33.6 | 43.7 | 31.0 | 36.0 |
| rustorbpy | 34.8 | 34.1 | 44.9 | 33.6 | 38.6 |
| omniORB C++ | 32.9 | 32.5 | 49.3 | 20.6 | 21.5 |
| omniORBpy | 33.8 | 34.7 | 51.8 | 21.7 | 22.2 |

any の往復（p50、µs）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 51.3 | 56.7 | 104 | 45.3 | 49.0 |
| rustorb C++ | 57.4 | 53.6 | 106 | 47.6 | 51.2 |
| rustorbpy | 92.9 | 94.9 | 132 | 83.5 | 88.7 |
| omniORB C++ | 37.7 | 38.6 | 78.3 | 26.0 | 28.7 |
| omniORBpy | 40.1 | 41.0 | 85.0 | 28.9 | 31.8 |

1 MiB の octet 列の echo（MB/s、往復の合計）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 1,801 | 1,529 | 1,394 | 795 | 1,419 |
| rustorb C++ | 1,344 | 932 | 1,061 | 931 | 1,327 |
| rustorbpy | 1,367 | 865 | 1,020 | 827 | 1,264 |
| omniORB C++ | 671 | 600 | 747 | 188 | 234 |
| omniORBpy | 759 | 663 | 761 | 165 | 165 |

1 MiB を送るだけ（`put`）／受け取るだけ（`get`）（MB/s）

| クライアント＼サーバー | rustorb (Rust) | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 2,545 ／ 2,089 | 1,348 ／ 1,357 | 2,398 ／ 1,519 | 2,165 ／ 1,456 |
| rustorbpy | 1,906 ／ 1,214 | 1,251 ／ 895 | 1,705 ／ 771 | 1,668 ／ 727 |
| omniORB C++ | 434 ／ 2,129 | 607 ／ 1,659 | 316 ／ 1,305 | 269 ／ 1,038 |
| omniORBpy | 913 ／ 2,219 | 495 ／ 1,580 | 293 ／ 850 | 219 ／ 527 |

oneway（毎秒の回数、全部届くまで）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 166,632 | 166,620 | 45,088 | 137,595 | 147,872 |
| rustorb C++ | 166,748 | 166,424 | 44,735 | 137,532 | 147,416 |
| rustorbpy | 149,620 | 151,739 | 45,267 | 120,780 | 126,715 |
| omniORB C++ | 192,560 | 192,971 | 44,911 | 162,674 | 169,442 |
| omniORBpy | 180,369 | 179,171 | 44,764 | 147,933 | 158,250 |

一つの参照を 4 スレッドから（毎秒の回数）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 91,417 | 89,245 | 35,255 | 103,141 | 86,959 |
| rustorb C++ | 88,948 | 89,362 | 35,656 | 101,520 | 86,351 |
| rustorbpy | 80,479 | 80,170 | 36,148 | 93,562 | 82,514 |
| omniORB C++ | 115,351 | 114,467 | 36,605 | 143,506 | 115,242 |
| omniORBpy | 105,173 | 104,021 | 36,531 | 130,182 | 111,563 |

- 小さな呼び出しは、rustorb の側が一つでもあると 30〜35 µs になる（omniORB どうしは 21〜22 µs）。Mac では rustorb の側ごとに 5 µs 前後延びたが、Windows では片側でほぼ全部の差が出る
- 大きなデータは、rustorb のクライアントが速い（omniORB C++ のサーバーにも 0.8 GB/s、omniORB どうしは 0.19 GB/s）。omniORB のクライアントは、どのサーバーにも送るのが遅い（`put` 0.2〜0.9 GB/s）。受け取る `get` は omniORB のクライアントでも rustorb のサーバーから 2.1〜2.2 GB/s 出る
- oneway は、omniORB C++ のクライアントから rustorb のサーバーへの 19.3 万回がいちばん速い。rustorb のクライアントから omniORB C++ へは 13.8 万回
- 4 スレッドは、omniORB C++ のクライアントから rustorb のサーバーへ 11.5 万回、rustorb のクライアントから omniORB C++ へ 10.3 万回。差はクライアントとサーバーの両方にある

言語ごと（Java・C#・C と omniORB C++ の組、TCP）：

| 場合 | Java | C# | C |
| --- | ---: | ---: | ---: |
| ping p50（L → omniORB C++） | 31.3 µs | 38.0 µs | 30.8 µs |
| ping p50（omniORB C++ → L） | 30.4 µs | 32.4 µs | 32.2 µs |
| oneway（omniORB C++ → L） | 19.2 万/s | 19.2 万/s | 19.4 万/s |
| 1 MiB の echo（L → omniORB C++） | 557 MB/s | 605 MB/s | 706 MB/s |
| 最初の呼び出し（L → omniORB C++） | 15.7 ms | 2.3 ms | 1.8 ms |

### 接続の確立と起動（Windows）

新しいクライアントのプロセスでの最初の `ping`（接続の確立を含む、10 回の中央値）と、そのプロセスの起動から終わりまで。

| 組 | 最初の呼び出し（µs） | クライアントのプロセス全体（ms） | サーバー起動時（MiB） |
| --- | ---: | ---: | ---: |
| rustorb (Rust) → rustorb (Rust) | 1,698 | 10.1 | 6.1 |
| rustorb C++ → rustorb C++ | 1,693 | 10.9 | 6.6 |
| rustorbpy → rustorbpy | 2,011 | 87.4 | 18.2 |
| Java → Java | 15,403 | 281 | 99.9 |
| C# → C# | 2,346 | 54.2 | 24.5 |
| C → C | 1,779 | 10.0 | 6.2 |
| omniORB C++ → omniORB C++ | 613 | 11.2 | 7.0 |
| omniORBpy → omniORBpy | 707 | 71.7 | 17.0 |
| rustorb (Rust) → omniORB C++ | 1,727 | 10.2 | 7.0 |
| omniORB C++ → rustorb (Rust) | 622 | 11.3 | 6.1 |

- 最初の呼び出しの差はクライアントの側で決まる。rustorb のクライアントは相手を問わず 1.7〜2.0 ms、omniORB のクライアントは相手を問わず 0.6〜0.8 ms
- Java・C# の行は rustorb の 6 実装だけの実行から

### CPU とメモリ（Windows）

1 回あたりの CPU 時間（µs）と、サーバーの最大のワーキングセット。

| 組 | クライアント CPU / ping | サーバー CPU / ping | クライアント CPU / 1 MiB | サーバー CPU / 1 MiB | クライアント CPU / oneway | サーバー CPU / oneway | サーバーの最大（MiB） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) → rustorb (Rust) | 22.0 | 22.5 | 371 | 581 | 6.04 | 10.9 | 14.6 |
| rustorb C++ → rustorb C++ | 25.1 | 23.0 | 1,064 | 987 | 5.96 | 11.1 | 39.4 |
| rustorbpy → rustorbpy | 26.6 | 34.9 | 987 | 1,227 | 4.97 | 38.9 | 43.6 |
| omniORB C++ → omniORB C++ | 9.66 | 13.4 | 488 | 1,832 | 6.00 | 3.06 | 24.1 |
| omniORBpy → omniORBpy | 13.0 | 13.1 | 1,046 | 839 | 6.37 | 3.75 | 25.8 |
| rustorb (Rust) → omniORB C++ | 24.9 | 13.8 | 573 | 1,572 | 7.32 | 3.36 | 24.2 |
| omniORB C++ → rustorb (Rust) | 12.9 | 27.5 | 498 | 735 | 5.07 | 9.49 | 22.7 |

- ping 1 回の CPU は、rustorb がクライアントで 2.3 倍、サーバーで 1.7 倍（Mac 2.3 倍・2.3 倍、クラウド 1.3 倍・1.8 倍）
- oneway のサーバーの CPU は rustorb 10.9 µs、omniORB C++ 3.1 µs。Windows では上限がこれで決まっていない（どちらも 16〜19 万回）が、CPU の差は残っている
- 1 MiB の echo の CPU は omniORB C++ のサーバーが 1,832 µs で、rustorb のサーバー（581 µs）の 3 倍

### ほかのマシンとのちがい

| 項目 | クラウド（Xeon 4 コア、Linux） | 実機（M5 Max、macOS） | Windows（Ryzen 7 260） |
| --- | --- | --- | --- |
| ping p50、rustorb どうし／omniORB C++ どうし | 41.7 ／ 30.4 µs（1.4 倍） | 19.2 ／ 12.3 µs（1.6 倍） | 33.0 ／ 20.6 µs（1.6 倍） |
| CPU / ping（クライアント・サーバー）、rustorb／omniORB C++ | 19.0・27.4 ／ 15.1・15.3 µs | 9.4・9.5 ／ 4.0・4.2 µs | 22.0・22.5 ／ 9.7・13.4 µs |
| 同一プロセスの ping、rustorb／omniORB C++ | 0.65 ／ 0.06 µs | 0.29 ／ 0.04 µs | 0.55 ／ 0.06 µs |
| oneway、rustorb どうし／omniORB C++ どうし | 47.6 万／12.3 万回 | 41.4 万／66.0 万回 | 16.7 万／16.3 万回 |
| 4 スレッド、rustorb どうし／omniORB C++ どうし | 13.7 万／22.3 万回 | 13.2 万／20.6 万回 | 9.1 万／14.4 万回 |
| 1 MiB の echo、rustorb どうし／omniORB C++ どうし | 3.6 ／ 3.8 GB/s | 12.5 ／ 3.4 GB/s | 1.80 ／ 0.19 GB/s |
| 1 MiB の `get`、rustorb どうし／omniORB C++ どうし | 3.0 ／ 4.9 GB/s | 10.3 ／ 11.9 GB/s | 2.09 ／ 1.31 GB/s |
| 最初の呼び出し、rustorb どうし／omniORB C++ どうし | 301 ／ 296 µs | 149 ／ 377 µs | 1,698 ／ 613 µs |
| 起動から終わり、rustorb／omniORB C++ | 2.3 ／ 4.6 ms | 2.8 ／ 5.1 ms | 10.1 ／ 11.2 ms |
| 起動時のメモリ、rustorb／omniORB C++ | 4.5 ／ 8.3 MiB | 2.9 ／ 3.5 MiB | 6.1 ／ 7.0 MiB（ワーキングセット） |

- 小さな呼び出しの比（1.4〜1.6 倍）と CPU の比（2 倍前後）は、Windows でも同じ。rustorb の 1 回あたりのコストの差で、OS によらない
- oneway と大きなデータが Windows で遅いのは omniORB も同じで、rustorb だけの問題ではない。大きなデータでは Windows では rustorb の方がずっと速い
- Windows で rustorb だけが悪いのは**最初の呼び出し**（omniORB の 2.8 倍。ほかのマシンでは rustorb の方が速いか同じ）。原因は Winsock の起動（約 1.1 ms）がプロセスの最初の接続に乗ること（#229）で、omniORB は ORB_init の中で払っていると見ている。ORB_init で起動するようにして 0.6 ms になった（#230）

### Windows でする仕事の候補

#227 の「結果からどれをするか決める」の材料。どれもまだ issue にしていない。

| 候補 | 根拠 | 見込み |
| --- | --- | --- |
| rustorb のクライアントの最初の呼び出し（1.7 ms） | Windows でだけ omniORB の 2.8 倍。クライアントの側で決まり、言語を問わない | 調べた（#229）：プロセスの最初のソケットが Winsock を起動する分（約 1.1 ms）が最初の呼び出しに乗っていた。ORB_init で起動するようにして 0.6 ms（omniORB と同じ）、プロセス全体の時間は変わらない（PR #230） |
| 小さな呼び出しの 1 回あたりのコスト | ping 1.6 倍、CPU 2 倍前後。ほかの OS と同じ差 | OS によらない課題なので、Windows 専用の仕事にはしない。段 2 相当（呼び出し元のスレッドが自分で読む）を Windows に入れるかは、IOCP で同じ形が取れないので設計から |
| 一つの参照を 4 スレッドから | omniORB C++ の 6 割 | 上と同じく 1 回あたりのコストが効く。Windows 専用ではない |
| oneway・大きなデータ | Windows では omniORB も同じくらい遅く、大きなデータは rustorb の方が速い | 今はしない。ソケットのバッファの大きさ（`SO_RCVBUF`・`SO_SNDBUF`）は、したくなったら試す |

### 速度の改善の後（Windows、9a9cfed）

上の表（36d91d5）の後の改善（Windows での最初の呼び出し #230、Windows でも呼び出し元のスレッドが自分で読む #232、Linux の #226 の後の #234〜#255、同一プロセスの型のままの呼び出し #210）がすべて入った main（9a9cfed、0.9.1）を、上と同じマシン・同じ omniORB / omniORBpy 4.3.4 の同じビルド・同じ rustc（1.100.1）・同じ回し方（各ケース 0.3 秒の慣らしのあと 2 秒、3 回の中央値）で測り直した。今回は rustorb の 6 実装と omniORB・omniORBpy の 8 実装を一度に回し、全 64 組（失敗なし）。電源プランは前と同じ「バランス」。「前」は上の表（36d91d5）。

同じ実装どうし（TCP）：

| 項目 | rustorb (Rust) 前 | 後 | omniORB C++ 前 | 後 |
| --- | ---: | ---: | ---: | ---: |
| ping p50（µs） | 33.0 | 20.6 | 20.6 | 20.0 |
| ping p99（µs） | 49.9 | 50.9 | 32.6 | 49.5 |
| CPU / ping クライアント・サーバー（µs） | 22.0・22.5 | 11.8・12.4 | 9.7・13.4 | 12.4・12.4 |
| any（µs） | 51.3 | 25.9 | 26.0 | 25.6 |
| struct 100 個（µs） | 85.3 | 48.7 | 36.6 | 37.8 |
| 1 MiB の echo（MB/s） | 1,801 | 2,585 | 188 | 379 |
| 1 MiB の `put`／`get`（MB/s） | 2,545 ／ 2,089 | 3,084 ／ 2,070 | 316 ／ 1,305 | 318 ／ 415 |
| oneway（回/s） | 16.7 万 | 21.2 万 | 16.3 万 | 22.0 万 |
| CPU / oneway クライアント・サーバー（µs） | 6.0・10.9 | 4.7・3.7 | 6.0・3.1 | 4.5・2.9 |
| 4 スレッド（回/s） | 9.1 万 | 16.9 万 | 14.4 万 | 17.6 万 |
| 4 プロセス（回/s） | 9.2 万 | 16.7 万 | 14.5 万 | 17.5 万 |
| 最初の呼び出し（µs） | 1,698 | 580 | 613 | 669 |
| クライアントのプロセス全体（ms） | 10.1 | 11.1 | 11.2 | 12.7 |
| サーバー起動時のワーキングセット（MiB） | 6.1 | 6.0 | 7.0 | 7.1 |

言語ごと（同じ実装どうし、TCP）：

| 組 | ping p50 前 → 後（µs） | any 前 → 後（µs） | 4 スレッド 前 → 後（回/s） | 最初の呼び出し 前 → 後（µs） |
| --- | ---: | ---: | ---: | ---: |
| rustorb C++ | 33.6 → 21.0 | 53.6 → 27.7 | 8.9 万 → 16.6 万 | 1,693 → 682 |
| rustorbpy | 44.9 → 33.5 | 132 → 97.1 | 3.6 万 → 4.1 万 | 2,011 → 700 |
| Java | 41.8 → 23.1 | 55.2 → 30.5 | 8.9 万 → 15.2 万 | 15,901 → 17,978 |
| C# | 32.9 → 21.9 | 54.5 → 29.3 | 8.9 万 → 15.6 万 | 2,335 → 1,186 |
| C | 33.3 → 21.2 | 51.5 → 27.2 | 8.9 万 → 15.9 万 | 1,717 → 681 |
| omniORBpy | 22.2 → 21.7 | 31.8 → 32.9 | 11.2 万 → 12.2 万 | 707 → 696 |

相互接続（後、ping p50、µs。行がクライアント、列がサーバー）：

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 20.6 | 21.0 | 32.1 | 21.0 | 22.2 |
| rustorb C++ | 21.0 | 21.0 | 32.7 | 21.2 | 22.6 |
| rustorbpy | 22.1 | 22.2 | 33.5 | 22.2 | 23.6 |
| omniORB C++ | 20.4 | 20.5 | 31.6 | 20.0 | 21.0 |
| omniORBpy | 21.2 | 21.4 | 32.2 | 21.0 | 21.7 |

同一プロセス（p50、µs。ping は 1 秒あたりの回数から）：

| | ping 前 | 後 | any 前 | 後 | struct 100 個 前 | 後 | 4 スレッド 前 → 後（回/s） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 0.55 | 0.17 | 4.4 | 0.5 | 33.2 | 2.8 | 206 万 → 418 万 |
| rustorb C++ | 0.66 | 0.55 | 5.2 | 4.5 | 29.7 | 25.5 | 199 万 → 267 万 |
| C | 0.68 | 0.58 | 4.4 | 3.9 | 49.5 | 46.7 | 221 万 → 243 万 |
| omniORB C++ | 0.064 | 0.067 | 0.30 | 0.30 | 3.1 | 3.2 | 240 万 → 184 万 |

- **小さな呼び出し**：rustorb どうしの ping は 33.0 → 20.6 µs で、omniORB C++ どうし（20.0 µs）との比は 1.6 倍から 1.03 倍になった。1 回の CPU もクライアント 11.8 µs・サーバー 12.4 µs で、omniORB C++（12.4・12.4 µs）と並んだ。any も並び（25.9 µs と 25.6 µs）、残る差は struct 100 個（1.3 倍）。rustorb の側が一つでもあると 10 µs 以上延びていた相互接続の差もなくなり、Python 以外の組はどれも 20〜23 µs
- **言語ごと**：rustorb の C++・C・C#・Java は ping 21〜23 µs で Rust とほぼ同じ。core の改善がそのまま効いている。rustorbpy は 33.5 µs（omniORBpy 21.7 µs）で、Python のサーバーの分が残る
- **4 スレッド**は 9.1 万 → 16.9 万回（omniORB C++ の 0.96 倍）、4 プロセスも 16.7 万回。#232 で呼び出し元のスレッドが読むようになった分が大きい
- **oneway**：rustorb どうし 21.2 万回、サーバーの 1 回の CPU は 10.9 → 3.7 µs（omniORB C++ 2.9 µs）。上限は前と同じくループバックの送受信で決まっていて、omniORB C++ どうし（22.0 万回）とほぼ同じ。rustorbpy のサーバーも 4.5 万 → 11.8 万回になった
- **最初の呼び出し**は #230 のとおり 1.7 ms → 0.58 ms で、omniORB C++（0.67 ms）と同じくらいになった。Windows で rustorb だけが悪かった項目はなくなった。Java の最初の呼び出し（18 ms）は JVM の分で、前と同じ
- **同一プロセス**：Rust は生成コードの型のままの呼び出し（#210）で ping 0.17 µs、any 0.5 µs、struct 100 個 2.8 µs（omniORB C++ 3.2 µs より速い）。octet 列も CDR を通らず、1 MiB の echo は 471 → 0.1 µs（omniORBpy と同じく領域を渡すだけ）。C++・C などは今の経路のままで、core の改善の分だけ速くなった
- **大きなデータ**は rustorb の方が速いまま（1 MiB の echo は rustorb どうし 2.6 GB/s、omniORB C++ どうし 0.38 GB/s）
- **ばらつき**：omniORB は同じビルドなのに、前と比べて ping p99（32.6 → 49.5 µs）、oneway（16.3 万 → 22.0 万回）、1 MiB の `get`（1.31 → 0.42 GB/s）、omniORBpy どうしの 8 MiB の echo（0.48 → 2.07 GB/s）が大きく動いた。同一プロセスの omniORB C++ の 4 スレッドも 240 万 → 184 万回。Windows のこのマシンでは、p99・oneway・大きなデータは実行の日ごとに大きくぶれる（OS の状態、ほかのプロセス、電源の管理など、原因は確かめていない）ので、この 3 つの前後の差は rustorb の変化とは読まない。rustorb C++ と C の 8 MiB の echo（1.32 → 1.12、1.53 → 1.14 GB/s）、同一プロセスの 8 MiB（3.4 → 1.9、6.5 → 2.9 GB/s）が下がったのも、同じ回で omniORB C++ の `get` が下がっているので、ここに入れて見ている（確かめていない）
- p50 の小さな呼び出しは omniORB の値がほとんど動いていない（ping 20.6 → 20.0 µs、any 26.0 → 25.6 µs）ので、rustorb の前後の差はそのまま改善と読める

上の「Windows でする仕事の候補」のうち、最初の呼び出しと小さな呼び出しの 1 回あたりのコスト・4 スレッドは、この時点で omniORB と同じくらいになった。Windows 専用の仕事として残るものはない。

## Linux の実機での結果（Intel Core i7-8700K、6c7d807）

[#226](https://github.com/rustorb/rustorb/issues/226)。速度の改善（#203）と Windows の修正（#230、#232）の後の main（6c7d807）を、Linux の実機（仮想マシンではない）で回した。omniORB・omniORBpy 4.3.4 も同じマシンで配布物からビルドして比べた。目的は、Mac で届かなかった目標（ping、CPU / ping、4 スレッド、1 MiB の `get`）が macOS のせいか、クラウドの仮想マシンのせいか、rustorb そのもののせいかを分けること。

### まとめ（Linux）

- **小さな呼び出しの往復**：ping p50 は omniORB C++ どうし 16.2 µs、rustorb どうし 22.3 µs（1.4 倍）。Mac・Windows（1.6 倍）より差が小さい。rustorb と omniORB を組むと 19〜23 µs
- **CPU**：ping 1 回でクライアント 13.2 µs・サーバー 12.9 µs（omniORB C++ は 9.2 µs・9.5 µs、どちらも 1.4 倍）。Mac（2.3 倍）・Windows（2.3 倍と 1.7 倍）より差がずっと小さい。コンテキストスイッチは rustorb も omniORB も ping 1 回に 1.0 回（Mac の rustorb のクライアントは 2 回）
- **同一プロセス**の ping は rustorb 0.68 µs、omniORB C++ 0.06 µs
- **oneway** は rustorb どうし 18.3 万回/s、omniORB C++ どうし 34.1 万回/s（omniORB C++ どうしは実行により 24〜34 万回）。上限は rustorb の**クライアント**で決まる：rustorb のクライアントは rustorbpy 以外のどのサーバーにも 17〜18 万回、omniORB C++ のクライアントから rustorb のサーバーへは 25.7 万回。1 回の CPU はクライアント 5.5 µs と 2.0 µs、サーバー 4.7 µs と 4.9 µs で、サーバーは omniORB と同じ
- **一つの参照を 4 スレッドから**：rustorb どうし 11.8 万回、omniORB C++ どうし 16.2 万回（1.4 倍）。小さな呼び出しの比と同じ
- **大きなデータ**はほぼ並ぶ。1 MiB の echo は rustorb どうし 5.4 GB/s、omniORB C++ どうし 3.0 GB/s、omniORBpy どうし 6.4 GB/s。`get` は 5.2 GB/s と 5.5 GB/s で、rustorb のクライアントのコンテキストスイッチは 1 回 8.7 回（omniORB 16 回）。Mac の `get` の差（11〜12 回と 1.7 回）は Linux にはない
- **giop:unix** は TCP より速い（rustorb 14.5 µs と 22.8 µs、omniORB C++ 6.7 µs と 16.4 µs）。クラウドで TCP より遅かったのは仮想マシンの事情。ただし rustorb は giop:unix では ping 1 回に 2.0 回のコンテキストスイッチ（TCP では 1.0 回）だった。返事は呼び出し元のスレッドが読んでいて、余分な 1 回は書き込みの登録で I/O スレッドが起きる分。PR #234 で直した（ping 17.2 → 12.8 µs、CPU 13.2・12.7 → 7.7・7.9 µs、[read-ownership.md](read-ownership.md#unix-ソケットの書き込みの登録234)）
- **ping の p99** は rustorb 67 µs、omniORB C++ 31 µs（2.2 倍）。p50 の比（1.4 倍）より大きい。Mac は 27.4 µs と 18.5 µs（1.5 倍）
- **rustorb が速いところ**：プロセスの起動から終わり（rustorb 1.7 ms、omniORB C++ 4.2 ms）、起動時のメモリ（5.0 MiB と 8.5 MiB）。最初の呼び出しは 317 µs と 328 µs で同じくらい
- **言語ごと**：C++・Java・C#・C は小さな呼び出しで Rust とほぼ同じ（23〜26 µs）。大きなデータは rustorb C++ のサーバーが遅い（1 MiB の echo 1.25 GB/s、サーバーの CPU 1,589 µs で Rust の 5 倍）。Ruby は大きな octet 列が遅い（82 MB/s、[c-ruby-octets.md](c-ruby-octets.md)）

### 環境（Linux）

- 自作のデスクトップ、Intel Core i7-8700K（6 コア 12 スレッド、2017 年の世代）、メモリ 15 GiB、Ubuntu 26.04.1、カーネル 7.0.0。CPU の周波数の調整は既定のまま（`powersave`、`balance_performance`）
- rustc 1.100.1（release ビルド）、GCC 15.2、Python 3.14.4、OpenJDK 25、.NET 10 SDK（C# のベンチは net8.0 向けなので `DOTNET_ROLL_FORWARD=Major` で動かした）、Ruby 3.3.8
- omniORB 4.3.4 / omniORBpy 4.3.4 は SourceForge の配布物（tar.bz2、MD5 が SourceForge の値と一致）を `configure` と `make` でビルドして `~/.local/omniorb-4.3.4` に入れた。omniORBpy は Python 3.14 向け。ソースは読んでいない
- クライアントとサーバーは同じマシンで、ループバックの TCP（`giop:tcp:127.0.0.1:`）と `giop:unix`。ほかのベンチは回さず、ほかの作業もしていない
- 測ったのは rustorb の Rust・C++・Python・Java・C#・C・Ruby、omniORB C++、omniORBpy の 9 実装
- 各ケース 0.3 秒の慣らしのあと 2 秒、3 回の中央値。失敗はなかった。rustorb どうしの ping p50 は、別々の 3 回の実行で 22.3〜22.8 µs に収まった

### 同一プロセス（Linux）

| | rustorb (Rust) | rustorb C++ | rustorbpy | Java | C# | C | Ruby | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ping（µs） | 0.68 | 0.79 | 2.47 | 1.04 | 0.90 | 0.81 | 2.64 | 0.06 | 0.46 |
| any（µs） | 5.02 | 5.84 | 65.9 | 9.79 | 8.56 | 4.58 | 31.7 | 0.24 | 1.91 |
| struct 100 個（µs） | 41.8 | 34.0 | 192 | 44.5 | 44.4 | 63.0 | 1,945 | 4.25 | 52.2 |
| octet 256 KiB（µs） | 157 | 281 | 381 | 46.4 | 162 | 184 | 5,360 | 85.0 | 0.60 |
| octet 1 MiB（µs） | 734 | 1,221 | 1,600 | 199 | 299 | 843 | 21,224 | 346 | 0.60 |
| octet 8 MiB（MB/s） | 2,366 | 1,348 | 1,091 | 6,028 | 1,602 | 1,957 | 68.8 | 5,808 | — |
| oneway（回/s） | 1,490,994 | 1,349,678 | 350,836 | 976,839 | 1,006,934 | 1,266,994 | 224,115 | 20,482,630 | 1,805,505 |
| 4 スレッド（回/s） | 1,172,675 | 1,160,522 | 92,106 | 1,113,258 | 1,081,825 | 1,105,883 | 39,101 | 3,257,094 | 188,319 |
| CPU / ping（µs） | 0.72 | 0.86 | 2.79 | 1.81 | 1.17 | 0.92 | 3.48 | 0.10 | 0.66 |

- octet 列は 16 KiB（rustorb 1.65 µs）から 256 KiB（157 µs）で跳ね上がる。Windows と同じ形で、大きな領域の確保と最初の書き込み（ページの割り当て）の分と見ている（未確認）。Java（1 MiB 199 µs）と C#（299 µs）は Rust（734 µs）より速い

### 別プロセス：同じ実装どうし（Linux）

| 組 | ping p50（µs） | ping p99（µs） | any（µs） | struct 100（µs） | 1 MiB（MB/s） | 8 MiB（MB/s） | oneway（回/s） | 4 スレッド（回/s） | 4 プロセス（回/s） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 22.3 | 68.1 | 32.2 | 71.5 | 5,441 | 5,410 | 182,808 | 117,653 | 116,084 |
| rustorb C++ | 23.0 | 68.8 | 34.8 | 64.0 | 1,251 | 1,074 | 178,465 | 114,771 | 113,839 |
| rustorbpy | 52.2 | 97.8 | 128 | 327 | 1,436 | 1,359 | 44,309 | 28,422 | 27,575 |
| Java | 25.5 | 70.9 | 41.8 | 85.7 | 2,599 | 2,752 | 160,514 | 108,651 | 104,963 |
| C# | 23.6 | 68.9 | 39.1 | 77.2 | 1,651 | 2,302 | 154,398 | 110,304 | 107,166 |
| C | 23.1 | 69.3 | 32.8 | 95.8 | 3,127 | 1,142 | 174,061 | 114,998 | 112,276 |
| Ruby | 39.4 | 84.4 | 95.1 | 2,256 | 81.9 | 71.8 | 75,257 | 41,328 | 50,772 |
| omniORB C++ | 16.2 | 29.4 | 23.7 | 36.2 | 2,994 | 2,759 | 341,225 | 162,296 | 165,043 |
| omniORBpy | 19.4 | 32.8 | 32.0 | 135 | 6,412 | 5,721 | 174,877 | 83,208 | 90,736 |

（Java・C#・C・Ruby の行は rustorb の 7 実装の全 49 組の実行から、ほかは omniORB を入れた実行から。両方にある rustorb どうしの値は 2% 以内で一致した）

### 相互接続（Linux）

行がクライアント、列がサーバー。

ping の往復（p50、µs）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 22.3 | 22.7 | 49.5 | 20.1 | 22.5 |
| rustorb C++ | 22.9 | 23.0 | 49.9 | 20.8 | 22.5 |
| rustorbpy | 25.4 | 25.8 | 52.2 | 23.0 | 25.0 |
| omniORB C++ | 18.9 | 19.2 | 45.2 | 16.2 | 18.1 |
| omniORBpy | 20.4 | 20.7 | 47.0 | 17.8 | 19.4 |

any の往復（p50、µs）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 32.2 | 33.8 | 88.5 | 29.2 | 33.9 |
| rustorb C++ | 33.7 | 34.8 | 88.7 | 30.2 | 34.4 |
| rustorbpy | 71.8 | 74.1 | 128 | 69.3 | 72.5 |
| omniORB C++ | 27.7 | 28.7 | 83.6 | 23.7 | 27.9 |
| omniORBpy | 31.3 | 33.3 | 86.4 | 27.6 | 32.0 |

1 MiB の octet 列の echo（MB/s、往復の合計）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 5,441 | 1,342 | 4,093 | 2,661 | 5,321 |
| rustorb C++ | 4,325 | 1,251 | 3,273 | 2,408 | 4,072 |
| rustorbpy | 1,640 | 823 | 1,436 | 2,279 | 4,040 |
| omniORB C++ | 5,634 | 3,782 | 4,303 | 2,994 | 6,443 |
| omniORBpy | 5,609 | 3,801 | 4,157 | 2,988 | 6,412 |

1 MiB を送るだけ（`put`）／受け取るだけ（`get`）（MB/s）

| クライアント＼サーバー | rustorb (Rust) | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 5,442 ／ 5,236 | 3,802 ／ 3,946 | 6,758 ／ 4,233 | 6,597 ／ 4,407 |
| rustorbpy | 4,519 ／ 4,293 | 3,268 ／ 3,240 | 5,373 ／ 3,534 | 5,369 ／ 3,570 |
| omniORB C++ | 5,772 ／ 5,894 | 3,912 ／ 4,381 | 6,051 ／ 5,465 | 6,071 ／ 5,435 |
| omniORBpy | 5,546 ／ 5,816 | 3,963 ／ 4,359 | 6,012 ／ 5,382 | 5,893 ／ 5,291 |

oneway（毎秒の回数、全部届くまで）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 182,808 | 182,823 | 44,281 | 178,402 | 173,208 |
| rustorb C++ | 178,118 | 178,465 | 45,010 | 171,976 | 165,372 |
| rustorbpy | 130,161 | 128,829 | 44,309 | 127,954 | 134,072 |
| omniORB C++ | 257,043 | 257,180 | 45,056 | 341,225 | 175,331 |
| omniORBpy | 209,098 | 208,222 | 45,047 | 377,719 | 174,877 |

一つの参照を 4 スレッドから（毎秒の回数）

| クライアント＼サーバー | rustorb (Rust) | rustorb C++ | rustorbpy | omniORB C++ | omniORBpy |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 117,653 | 116,182 | 29,022 | 131,524 | 87,540 |
| rustorb C++ | 116,278 | 114,771 | 28,706 | 129,925 | 89,254 |
| rustorbpy | 93,897 | 91,666 | 28,422 | 102,178 | 80,899 |
| omniORB C++ | 136,640 | 137,834 | 28,943 | 162,296 | 91,101 |
| omniORBpy | 97,620 | 97,387 | 28,633 | 107,757 | 83,208 |

- 小さな呼び出しは、rustorb の側ごとに 2〜3 µs 延びる（omniORB C++ どうし 16.2 µs、片側が rustorb で 18.9〜20.1 µs、両側で 22.3 µs）。Windows のように片側でほぼ全部の差が出ることはない
- oneway は、行（クライアント）で決まる。rustorb のクライアントは rustorbpy 以外のどのサーバーにも 17〜18 万回、omniORB C++ のクライアントは rustorb のサーバーに 25.7 万回、omniORB C++ のサーバーに 34.1 万回
- 大きなデータは、`put`・`get` がどの組も 3〜7 GB/s でほぼ並ぶ。echo は rustorb C++ のサーバー（1.3〜3.8 GB/s）と omniORB C++ のサーバー（2.3〜3.0 GB/s）が遅め
- 4 スレッドは、omniORB C++ のクライアントから rustorb のサーバーへ 13.7 万回、rustorb のクライアントから omniORB C++ へ 13.2 万回。差はクライアントとサーバーの両方に半分ずつある

言語ごと（Java・C#・C・Ruby と omniORB C++ の組、TCP）：

| 場合 | Java | C# | C | Ruby |
| --- | ---: | ---: | ---: | ---: |
| ping p50（L → omniORB C++） | 21.9 µs | 20.8 µs | 20.5 µs | 23.0 µs |
| ping p50（omniORB C++ → L） | 19.8 µs | 19.2 µs | 19.3 µs | 31.2 µs |
| oneway（omniORB C++ → L） | 25.5 万/s | 49.1 万/s | 25.2 万/s | 8.3 万/s |
| 1 MiB の echo（L → omniORB C++） | 2,073 MB/s | 1,906 MB/s | 2,470 MB/s | 183 MB/s |
| 最初の呼び出し（L → omniORB C++） | 5.4 ms | 1.0 ms | 257 µs | 198 µs |

### 接続の確立と起動（Linux）

新しいクライアントのプロセスでの最初の `ping`（接続の確立を含む）と、そのプロセスの起動から終わりまで。

| 組 | 最初の呼び出し（µs） | クライアントのプロセス全体（ms） | サーバー起動時（MiB） |
| --- | ---: | ---: | ---: |
| rustorb (Rust) → rustorb (Rust) | 317 | 1.7 | 5.0 |
| rustorb C++ → rustorb C++ | 342 | 1.8 | 7.4 |
| rustorbpy → rustorbpy | 454 | 61.5 | 21.7 |
| Java → Java | 5,564 | 288 | 109 |
| C# → C# | 1,045 | 38.6 | 31.7 |
| C → C | 308 | 1.6 | 6.2 |
| Ruby → Ruby | 294 | 66.2 | 25.6 |
| omniORB C++ → omniORB C++ | 328 | 4.2 | 8.5 |
| omniORBpy → omniORBpy | 366 | 36.8 | 19.7 |
| rustorb (Rust) → omniORB C++ | 213 | 1.7 | 8.5 |
| omniORB C++ → rustorb (Rust) | 354 | 4.2 | 5.0 |

- Windows で rustorb のクライアントだけ遅かった最初の呼び出しは、Linux では起きない（omniORB と同じくらい）

### giop:unix（Linux）

同じ実装どうし、TCP と `giop:unix` を同じ実行で回した。

| 組 | ping p50 TCP／unix（µs） | ping p99 TCP／unix（µs） | any TCP／unix（µs） | 1 MiB の echo TCP／unix（MB/s） | oneway TCP／unix（回/s） | 4 スレッド TCP／unix（回/s） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 22.8 ／ 14.5 | 67.0 ／ 28.9 | 32.6 ／ 27.0 | 5,147 ／ 7,219 | 18.5 万 ／ 43.8 万 | 11.8 万 ／ 16.8 万 |
| rustorb C++ | 23.2 ／ 17.8 | 68.8 ／ 29.6 | 34.9 ／ 31.9 | 1,232 ／ 1,055 | 17.9 万 ／ 39.9 万 | 11.6 万 ／ 16.3 万 |
| rustorbpy | 52.1 ／ 40.0 | 98.1 ／ 73.1 | 128 ／ 120 | 1,432 ／ 1,345 | 4.4 万 ／ 4.5 万 | 2.9 万 ／ 2.8 万 |
| omniORB C++ | 16.4 ／ 6.7 | 31.1 ／ 14.3 | 23.4 ／ 13.4 | 2,985 ／ 3,391 | 23.6 万 ／ 39.7 万 | 16.3 万 ／ 30.9 万 |
| omniORBpy | 19.5 ／ 9.6 | 34.9 ／ 23.6 | 32.6 ／ 21.0 | 6,332 ／ 10,510 | 16.8 万 ／ 16.6 万 | 8.2 万 ／ 8.5 万 |

- どの実装も giop:unix の方が速い。クラウドで rustorb の giop:unix が TCP より遅かった（55.6 µs と 41.7 µs）のは、この実機では起きない
- giop:unix の ping は rustorb 14.5 µs、omniORB C++ 6.7 µs（2.2 倍）で、TCP（1.4 倍）より差が大きい。rustorb のクライアントは giop:unix では ping 1 回に 2.0 回のコンテキストスイッチ（omniORB 1.1 回、rustorb の TCP 1.0 回）、CPU はクライアント 11.7 µs・サーバー 11.9 µs（omniORB C++ 5.1 µs・5.1 µs）。`--stats` で見ると、返事は呼び出し元のスレッドが読んでいて（`replies_read_here` 1.0）、余分な 1 回は I/O スレッド（`server.csw[rustorb-io]` 1.0、TCP では 0.015）。Linux は Unix ソケットを、相手が読むたびに書けると知らせるので、書き込みの登録が 1 メッセージごとに I/O スレッドを起こしていた。PR #234 で、Unix ソケットは書き込みが詰まった間だけ登録するようにした（[read-ownership.md](read-ownership.md#unix-ソケットの書き込みの登録234)）
- omniORB C++ どうしの oneway は、この実行では TCP 23.6 万回（ほかの実行では 24.9 万回と 34.1 万回）と、実行ごとのばらつきが大きい。rustorb どうしは 17.6〜18.5 万回に収まる

### CPU とメモリ（Linux）

1 回あたりの CPU 時間（µs）と、サーバーの最大の RSS。

| 組 | クライアント CPU / ping | サーバー CPU / ping | クライアント CPU / 1 MiB | サーバー CPU / 1 MiB | クライアント CPU / oneway | サーバー CPU / oneway | サーバーの最大（MiB） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) → rustorb (Rust) | 13.2 | 12.9 | 297 | 311 | 5.5 | 4.7 | 22.2 |
| rustorb C++ → rustorb C++ | 13.4 | 13.2 | 437 | 1,589 | 5.6 | 4.8 | 62.9 |
| rustorbpy → rustorbpy | 16.9 | 41.7 | 1,201 | 465 | 2.8 | 22.4 | 49.8 |
| omniORB C++ → omniORB C++ | 9.2 | 9.5 | 272 | 615 | 2.0 | 4.9 | 26.8 |
| omniORBpy → omniORBpy | 10.9 | 11.4 | 252 | 257 | 1.9 | 11.3 | 29.1 |
| rustorb (Rust) → omniORB C++ | 12.9 | 10.2 | 346 | 642 | 5.6 | 3.7 | 24.8 |
| omniORB C++ → rustorb (Rust) | 9.9 | 13.1 | 262 | 304 | 3.9 | 3.6 | 22.2 |

- ping 1 回の CPU は、rustorb がクライアントで 1.4 倍、サーバーで 1.4 倍（Mac 2.3 倍・2.3 倍、Windows 2.3 倍・1.7 倍、クラウド 1.3 倍・1.8 倍）
- oneway のクライアントの CPU は rustorb 5.5 µs、omniORB C++ 2.0 µs（2.8 倍）。oneway の上限はこれで決まる（1 / 5.5 µs ≒ 18 万回）。サーバーの CPU は omniORB と同じ（4.7 µs と 4.9 µs）
- 1 MiB の echo の CPU は、rustorb C++ のサーバーが 1,589 µs で Rust のサーバー（311 µs）の 5 倍。C++ のバインディングでの octet 列の受け渡しのコピー

### ほかのマシンとのちがい（Linux を足して）

| 項目 | Linux 実機（i7-8700K） | クラウド（Xeon 4 コア、Linux） | Mac（M5 Max） | Windows（Ryzen 7 260） |
| --- | --- | --- | --- | --- |
| ping p50、rustorb どうし／omniORB C++ どうし | 22.3 ／ 16.2 µs（1.4 倍） | 41.7 ／ 30.4 µs（1.4 倍） | 19.2 ／ 12.3 µs（1.6 倍） | 33.0 ／ 20.6 µs（1.6 倍） |
| CPU / ping（クライアント・サーバー）、rustorb／omniORB C++ | 13.2・12.9 ／ 9.2・9.5 µs | 19.0・27.4 ／ 15.1・15.3 µs | 9.4・9.5 ／ 4.0・4.2 µs | 22.0・22.5 ／ 9.7・13.4 µs |
| クライアントのコンテキストスイッチ / ping、rustorb／omniORB C++ | 1.0 ／ 1.0 | 1.04 ／ 1.0 | 2 ／ 1 | — |
| 同一プロセスの ping、rustorb／omniORB C++ | 0.68 ／ 0.06 µs | 0.65 ／ 0.06 µs | 0.29 ／ 0.04 µs | 0.55 ／ 0.06 µs |
| oneway、rustorb どうし／omniORB C++ どうし | 18.3 万／34.1 万回 | 47.6 万／12.3 万回 | 41.4 万／66.0 万回 | 16.7 万／16.3 万回 |
| 4 スレッド、rustorb どうし／omniORB C++ どうし | 11.8 万／16.2 万回 | 13.7 万／22.3 万回 | 13.2 万／20.6 万回 | 9.1 万／14.4 万回 |
| 1 MiB の echo、rustorb どうし／omniORB C++ どうし | 5.4 ／ 3.0 GB/s | 3.6 ／ 3.8 GB/s | 12.5 ／ 3.4 GB/s | 1.80 ／ 0.19 GB/s |
| 1 MiB の `get`、rustorb どうし／omniORB C++ どうし | 5.2 ／ 5.5 GB/s | 3.0 ／ 4.9 GB/s | 10.3 ／ 11.9 GB/s | 2.09 ／ 1.31 GB/s |
| giop:unix の ping、rustorb／omniORB C++ | 14.5 ／ 6.7 µs（TCP より速い） | 55.6 ／ 23.0 µs（rustorb は TCP より遅い） | 12.6 ／ 6.1 µs | — |
| 最初の呼び出し、rustorb どうし／omniORB C++ どうし | 317 ／ 328 µs | 301 ／ 296 µs | 149 ／ 377 µs | 1,698 ／ 613 µs |
| 起動から終わり、rustorb／omniORB C++ | 1.7 ／ 4.2 ms | 2.3 ／ 4.6 ms | 2.8 ／ 5.1 ms | 10.1 ／ 11.2 ms |
| 起動時のメモリ、rustorb／omniORB C++ | 5.0 ／ 8.5 MiB | 4.5 ／ 8.3 MiB | 2.9 ／ 3.5 MiB | 6.1 ／ 7.0 MiB |

- Linux の実機では、小さな呼び出しの CPU の比が 1.4 倍で、Mac・Windows の 2.3 倍よりずっと小さい。コンテキストスイッチも omniORB と同じ 1 回。Mac の CPU の差の半分くらいは macOS の経路（クライアントの 2 回のコンテキストスイッチ）による、という #226 の見立てに合う
- 大きなデータの `get` も Linux では omniORB とほぼ並ぶ（5.2 と 5.5 GB/s）。Mac の `get` の差は macOS の受信の経路（`SO_RCVLOWAT` が無い）による見立てに合う
- oneway は、クラウドでは rustorb が omniORB の 3.9 倍、Linux の実機では omniORB の半分と、マシンで向きが逆になる。この実機では rustorb のクライアントの 1 回の CPU（5.5 µs）が上限を決める。クラウドの omniORB C++ どうしの 12.3 万回は、仮想マシンでの omniORB の事情と見ている（未確認）

### 届かなかった目標の次の手（#226）

[perf-plan.md](perf-plan.md#目標) の目標のうち Mac で届かなかったものを、Linux の結果で分けた。どれもまだ issue にしていない。

| 目標 | Linux の実機 | 見立て | 次の手 |
| --- | --- | --- | --- |
| ping p50 15 µs 以下 | 22.3 µs（omniORB 16.2 µs、1.4 倍） | 差の半分くらいは macOS の経路。残りは rustorb の 1 回あたりの CPU（片側 3〜4 µs） | macOS で呼び出し元のスレッドが自分で読む経路を確かめる（macOS の仕事）。1 要求の経路の CPU を perf で見る（全体の仕事） |
| CPU / ping 6 µs 以下 | 13.2・12.9 µs（9.2・9.5 µs、1.4 倍） | 同上。Linux では比が 1.4 倍で、Mac の 2.3 倍の差の多くは macOS | 同上 |
| 4 スレッドから 18 万回/s | 11.8 万回/s（16.2 万回/s、1.4 倍） | 小さな呼び出しの比と同じ。1 回のコストが効く | 上の 1 回あたりの CPU を減らせば付いてくる。専用の仕事にはしない |
| 1 MiB の `get` 10 GB/s | 4.4 GB/s（omniORBpy のサーバーから。omniORB C++ のクライアントは 5.4 GB/s）、rustorb どうし 5.2 GB/s | Linux では差が 2 割以下で、コンテキストスイッチも omniORB より少ない。Mac の差は macOS の受信の経路 | macOS で `SO_RCVLOWAT` に当たる調整か、呼び出し元のスレッドが大きな返事を自分で読む経路（macOS の仕事） |

Linux で新しく見えたもの：

| 候補 | 根拠 | 見込み |
| --- | --- | --- |
| giop:unix の余分な起床 | rustorb は giop:unix で ping 1 回に 2.0 回のコンテキストスイッチ（TCP 1.0 回）、omniORB C++ の 2.2 倍 | した（PR #234）：原因は書き込みの登録。Unix ソケットは書き込みが詰まった間だけ登録するようにして、ping 17.2 → 12.8 µs、CPU 4 割減、4 スレッド +11%。p99 は 33 → 59 µs に延びて TCP（64 µs）と同じくらいになった |
| oneway のクライアントの送信の経路 | rustorb のクライアントの CPU が 1 回 5.5 µs（omniORB C++ 2.0 µs）で、Linux の実機では oneway の上限を決めている | クライアントの oneway の 1 回の経路を perf で見る |
| ping の p99 | rustorb 67 µs、omniORB C++ 31 µs（p50 の比 1.4 倍に対して 2.2 倍）。giop:unix では 29 µs と 14 µs | 長くかかる呼び出しがどこで待っているかを調べる（スレッドの起床か、CPU の省電力の状態からの戻りか、未確認） |
| rustorb C++ の大きなデータ | rustorb C++ のサーバーは 1 MiB の echo で CPU 1,589 µs（Rust 311 µs）。Windows でも C++ どうし 0.93 GB/s と Rust の半分 | C++ のバインディングでの octet 列の受け渡しのコピーを減らす |

### 速度の改善の後（Linux、da48148）

[#226](https://github.com/rustorb/rustorb/issues/226) の後の Linux での改善（#234〜#255：giop:unix の書き込みの登録、LTO と `#[inline]`、要求ヘッダの使い回し、ロックの削減、メッセージの読み書きのバッファ、CDR の速い経路、同一プロセスの型のままの呼び出し #210 と rustorb-idl 0.7.0）の後の main（da48148）を、上と同じマシン・同じ組み合わせ・同じ回し方で測り直した（5,133 回の実行、失敗なし）。「前」は上の表（6c7d807）。omniORB の列は同じ配布物なので、ばらつきの目安になる。

同じ実装どうし（TCP）：

| 項目 | rustorb (Rust) 前 | 後 | omniORB C++ 前 | 後 |
| --- | ---: | ---: | ---: | ---: |
| ping p50（µs） | 22.6 | 19.9 | 16.2 | 16.1 |
| ping p99（µs） | 67.0 | 33.6 | 29.4 | 29.8 |
| CPU / ping クライアント・サーバー（µs） | 13.1・13.1 | 11.3・11.6 | 9.2・9.5 | 9.2・9.5 |
| any（µs） | 32.6 | 27.8 | 23.7 | 23.7 |
| struct 100 個（µs） | 71.7 | 53.4 | 36.2 | 35.5 |
| 1 MiB の echo（MB/s） | 5,040 | 5,442 | 2,994 | 3,022 |
| 1 MiB の `get`（MB/s） | 5,351 | 5,434 | 5,465 | 5,461 |
| oneway（回/s） | 18.2 万 | 21.1 万 | 34.1 万 | 40.3 万 |
| CPU / oneway クライアント・サーバー（µs） | 5.5・4.9 | 4.6・4.2 | 2.0・4.9 | 1.2・4.8 |
| 4 スレッド（回/s） | 11.8 万 | 14.1 万 | 16.2 万 | 16.6 万 |

同一プロセス（p50、µs）：

| | ping 前 | 後 | any 前 | 後 | struct 100 個 前 | 後 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| rustorb (Rust) | 0.68 | 0.26 | 5.0 | 0.70 | 41.8 | 3.8 |
| rustorb C++ | 0.79 | 0.70 | 5.8 | 4.8 | 34.0 | 26.2 |
| C | 0.81 | 0.70 | 4.6 | 3.7 | 63.0 | 54.5 |
| omniORB C++ | 0.06 | 0.06 | 0.24 | 0.23 | 4.2 | 4.2 |

giop:unix（同じ実装どうし）：

| 項目 | rustorb (Rust) 前 | 後 | omniORB C++ 前 | 後 |
| --- | ---: | ---: | ---: | ---: |
| ping p50（µs） | 14.5 | 10.6 | 6.7 | 7.2 |
| ping p99（µs） | 28.9 | 15.0 | 14.3 | 14.2 |
| CPU / ping クライアント・サーバー（µs） | 11.7・11.9 | 6.1・6.0 | 5.1・5.1 | 5.1・5.0 |
| クライアントのコンテキストスイッチ / ping | 2.0 | 1.0 | 1.1 | 1.2 |
| oneway（回/s） | 43.8 万 | 68.9 万 | 39.7 万 | 35.3 万 |
| 4 スレッド（回/s） | 16.8 万 | 23.0 万 | 30.9 万 | 31.3 万 |

- **小さな呼び出し**：rustorb どうしの ping は 22.6 → 19.9 µs で、omniORB C++ どうし（16.1 µs）との比は 1.4 倍から 1.24 倍になった。1 回の CPU は両側とも 1.8 µs 減った（omniORB の 1.2 倍）。片側が rustorb の組は 18〜19 µs（rustorb → omniORB C++ 19.0 µs、omniORB C++ → rustorb 17.5 µs）
- **p99** は 67 → 34 µs と半分になり、omniORB（30 µs）に近づいた。p50 との比が omniORB と同じ形になった
- **同一プロセス**：Rust は生成コードの型のままの呼び出し（#210）で ping 0.26 µs、any 0.70 µs、struct 100 個 3.8 µs（omniORB C++ 4.2 µs より速い）。any と struct は CDR を通らなくなった分がそのまま効いている。ほかの言語（C++・C など）は今の経路のまま、core の改善の分だけ速くなった
- **oneway**：rustorb どうし 21.1 万回、rustorb のクライアントから omniORB C++ のサーバーへは 17.8 万 → 37.5 万回と倍になった。クライアントの 1 回の CPU は 4.6 µs（omniORB C++ 1.2 µs）で、まだ rustorb どうしの上限を決めている
- **giop:unix** は #234 でコンテキストスイッチが 1 回になり、ping 10.6 µs、CPU は半分、oneway は omniORB C++ より多い 68.9 万回
- **4 スレッド**は 14.1 万回（omniORB C++ の 0.85 倍）。omniORB C++ のクライアントから rustorb のサーバーへは 15.4 万回で、omniORB C++ どうしとほぼ並ぶ
- **大きなデータ**・最初の呼び出し（278 µs）・起動から終わり（1.7 ms）・起動時のメモリ（4.4 MiB）は落ちていない。rustorb C++ のサーバーの 1 MiB の echo（1.24 GB/s、CPU 1,576 µs）は変わっていない（C++ のバインディングのコピー、上の候補のまま）
- omniORB C++ どうしの oneway（34.1 万 → 40.3 万回）は、上に書いた実行ごとのばらつきの範囲

## 差の見立てと改善の候補

測った結果からの見立てで、プロファイルでの確認はまだしていない。直すなら、それぞれ issue にしてから取りかかる。

改善の計画と予備のプロファイルは [perf-plan.md](perf-plan.md)（tracking issue #203）にある。

| 差 | 大きさ | 見立て | 候補 |
| --- | --- | --- | --- |
| 同一プロセスの呼び出し | 3.3 µs と 0.08 µs | 同じプロセスでも CDR に組み立て、サーバーの経路を通す | 生成コードの型どうしでサーバントを直接呼ぶ近道（PI・POA の状態・スレッドのポリシーを守れる場合に限る） |
| 小さな呼び出しの往復と CPU | +9 µs／側、CPU 2.3〜2.7 倍 | I/O タスクとスレッドの間の受け渡しと起床 | perf でクライアントとサーバーの 1 回の経路を見る。`-ORBfollowLinger` の効果も測る |
| 一つの参照を複数スレッドから | 2.8 万回と 20 万回 | 1 本の接続に多重化し、読み書きがその接続で直列になる | 同時の呼び出しの数に応じて接続を増やす設定（omniORB の `maxGIOPConnectionPerServer` に当たるもの） |
| サーバーの oneway・並行の処理 | 5.8 万回と 13 万回 | 1 要求あたりのディスパッチ（プールへの受け渡し）が重い | サーバーの 1 要求の経路のプロファイル |
| 大きなデータ（クライアント） | omniORB の半分以下 | 送るときの組み立てと受け取ったあとのコピー、大きな領域の確保 | Rust の生成コードで `Octets`（共有）を返す・受ける API、バッファの再利用 |
| 大きなデータ（Rust のサーバー） | rustorbpy のサーバーより遅い | `&[u8]` を渡す前と返り値の `Vec<u8>` のコピー | 同上 |
| giop:unix | TCP より遅い | スレッドで読む経路が Unix ソケットで働いていない？ | 経路を確かめる |
| C の octet 列 | 1 MiB で 10 ms | 型記述をたどって 1 要素ずつ処理 | octet・基本型の列はまとめてコピー |
| Ruby の octet 列 | 1 MiB で 0.2 秒 | Integer の Array として受け取るマッピング | バイナリの String で受け取る（マッピングの変更なので互換に注意） |

速いところ（起動、最初の呼び出し、起動時のメモリ、oneway の送信）は、そのままでよい。

## 再現のしかた

```sh
pip install -r tools/rustorb-idl.txt
# omniORB / omniORBpy（バイナリとして使う。下は配布物をビルドして /opt/omniorb に入れた場合）
export OMNIIDL=/opt/omniorb/bin/omniidl OMNIORB_PREFIX=/opt/omniorb
interop/bench/run-bench.py                                   # 全実装、全組（時間がかかる）
interop/bench/run-bench.py --impls rustorb,omniorbcpp,omniorbpy --repeat 3
interop/bench/run-bench.py --modes pairs --pairs same --transports tcp,unix
```

このページの表は、次の 8 回の実行の `result.json` を合わせたもの（`interop/out/bench/` に残る）。

| 実行 | 内容 |
| --- | --- |
| `--modes inproc`（rustorb の全言語）、`--modes inproc --impls omniorbcpp,omniorbpy` | 同一プロセス |
| `--modes pairs --pairs all --impls rustorb,rustorbcpp,rustorbpy,omniorbcpp,omniorbpy` | 相互接続の 25 組 |
| `--modes pairs --pairs L:L,L:rustorb,L:omniorbcpp,omniorbcpp:L`（L は Java・C#・C・Ruby） | 言語ごと |
| `--modes pairs --pairs same --transports unix` | giop:unix |
| `--modes pairs --pairs same --cases first` | 接続の確立と起動 |

実機（macOS）の表は、次の 5 回の実行から（omniORB は `OMNIIDL=~/.local/omniorb-4.3.4/bin/omniidl OMNIORB_PREFIX=~/.local/omniorb-4.3.4`、Java・C#・C・Ruby は除く）。

| 実行 | 内容 |
| --- | --- |
| `--impls rustorb,rustorbcpp,rustorbpy --modes inproc`、`--impls omniorbcpp,omniorbpy --modes inproc` | 同一プロセス |
| `--impls rustorb,rustorbcpp,rustorbpy,omniorbcpp,omniorbpy --modes pairs --pairs all` | 相互接続の 25 組、接続の確立と起動 |
| 同じ 5 実装で `--modes pairs --pairs same --transports unix` | giop:unix |
| 同じ 5 実装で `--modes pairs --pairs all --cases ping,octets:1048576,any,oneway` | CPU とメモリ（`ps` で取るように直したあと） |

Windows の表は、次の 3 回の実行から（PowerShell、`JAVA_HOME` に JDK 25。cl は Visual Studio・Build Tools の `vcvars64.bat` から run-bench.py が見つける。omniORB は `OMNIORB_PREFIX` にビルドした木、`OMNIIDL` に `bin\x86_win32\omniidl.exe`）。

| 実行 | 内容 |
| --- | --- |
| `python interop/bench/run-bench.py --impls rustorb,rustorbcpp,rustorbpy,rustorbjava,rustorbcs,rustorbc` | rustorb の同一プロセス、rustorb の 6 実装の全 36 組 |
| `python interop/bench/run-bench.py --modes inproc --impls omniorbcpp,omniorbpy` | omniORB の同一プロセス |
| `python interop/bench/run-bench.py --modes pairs --pairs <5 実装の 25 組と L:omniorbcpp,omniorbcpp:L>`（L は Java・C#・C） | 相互接続、言語ごと、接続の確立と起動、CPU とメモリ |

Linux の実機の表は、次の 5 回の実行から（`OMNIIDL=~/.local/omniorb-4.3.4/bin/omniidl OMNIORB_PREFIX=~/.local/omniorb-4.3.4`、`JAVA_HOME` に OpenJDK 25、`DOTNET_ROLL_FORWARD=Major`）。

| 実行 | 内容 |
| --- | --- |
| `--quick --stats` | 短い組と rustorb の内部の数 |
| `--modes inproc`（9 実装） | 同一プロセス |
| `--modes pairs --pairs <5 実装の 25 組と L:omniorbcpp,omniorbcpp:L>`（L は Java・C#・C・Ruby） | 相互接続、言語ごと、接続の確立と起動、CPU とメモリ |
| `--modes pairs --pairs all`（rustorb の 7 実装、49 組） | 同じ実装どうしの Java・C#・C・Ruby の行 |
| `--modes pairs --pairs same --transports tcp,unix`（5 実装） | giop:unix |

同じマシンで測った値どうしだけを比べる。別のマシンに分けたクライアントとサーバーでの結果は、取れたらここに足す。

1 回だけ、rustorb Ruby のクライアントから rustorb (Rust) のサーバーへの oneway で、クライアントが何も出力せずに終わった（3 回のうち 1 回）。同じ組をあと 4 回回しても再現しなかった。
