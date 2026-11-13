.class public Lmj/Screen;
.super Ljava/lang/Object;
.source "Screen.java"


# static fields
.field public static final TITLE:Ljava/lang/String;

.field private static a:[J


# direct methods
.method static constructor <clinit>()V
    .registers 42

    const/16 v0, 0x8

    .line 10
    new-array v1, v0, [J

    sput-object v1, Lmj/Screen;->a:[J

    const/4 v2, 0x0

    const-wide/32 v3, 0x1a5c8d3d

    .line 16
    aput-wide v3, v1, v2

    const/4 v5, 0x1

    const-wide/32 v6, 0x3105e90c

    .line 17
    aput-wide v6, v1, v5

    const/4 v8, 0x2

    const-wide/32 v9, 0x68e42710

    .line 18
    aput-wide v9, v1, v8

    const/4 v11, 0x3

    const-wide/32 v12, 0x5e0d7ced

    .line 19
    aput-wide v12, v1, v11

    const/4 v14, 0x4

    move-object/from16 v16, v1

    const/16 v15, 0x8

    const-wide/32 v0, 0x71784888

    .line 20
    aput-wide v0, v16, v14

    const/16 v17, 0x5

    const/16 v18, 0x4

    const/16 v19, 0x8

    const-wide/32 v14, 0x2009f844

    .line 21
    aput-wide v14, v16, v17

    const/16 v20, 0x6

    const-wide/32 v14, 0x7a961bcc

    .line 22
    aput-wide v14, v16, v20

    const/16 v23, 0x7

    const-wide/32 v14, 0x4d61b533

    .line 23
    aput-wide v14, v16, v23

    const/16 v16, 0x0

    long-to-int v2, v3

    const v24, 0x677b0f50

    xor-int v2, v2, v24

    int-to-byte v2, v2

    const/16 v24, 0x1

    long-to-int v5, v6

    const v25, 0x3fd64ae9

    xor-int v5, v5, v25

    int-to-byte v5, v5

    const/16 v25, 0x2

    long-to-int v8, v9

    const v26, 0x19a5af77

    xor-int v8, v8, v26

    int-to-byte v8, v8

    const/16 v26, 0x3

    long-to-int v11, v12

    const v27, 0x3f5fc68c

    xor-int v11, v11, v27

    int-to-byte v11, v11

    long-to-int v12, v0

    const v13, 0x6e52706a

    xor-int/2addr v12, v13

    int-to-byte v12, v12

    const-wide/32 v0, 0x2009f844

    long-to-int v13, v0

    const v0, 0x17b3df46

    xor-int/2addr v0, v13

    int-to-byte v0, v0

    const-wide/32 v9, 0x7a961bcc

    long-to-int v1, v9

    const v9, 0x57c5a175

    xor-int/2addr v1, v9

    int-to-byte v1, v1

    long-to-int v9, v14

    const v10, 0x5be24788

    xor-int/2addr v9, v10

    int-to-byte v9, v9

    long-to-int v10, v3

    const v13, 0x7fc4e3bd

    xor-int/2addr v10, v13

    int-to-byte v10, v10

    long-to-int v13, v6

    const v30, 0xdb0dc85    # 1.0899926E-30f

    xor-int v13, v13, v30

    int-to-byte v13, v13

    const-wide/32 v6, 0x68e42710

    long-to-int v3, v6

    const v4, 0x2d9a5545

    xor-int/2addr v3, v4

    int-to-byte v3, v3

    const-wide/32 v6, 0x5e0d7ced

    long-to-int v4, v6

    const v6, 0x44829aca

    xor-int/2addr v4, v6

    int-to-byte v4, v4

    const-wide/32 v6, 0x71784888

    long-to-int v14, v6

    const v6, 0xaf7d057

    xor-int/2addr v6, v14

    int-to-byte v6, v6

    const-wide/32 v14, 0x2009f844

    long-to-int v7, v14

    const v14, 0x3da959a5

    xor-int/2addr v7, v14

    int-to-byte v7, v7

    const-wide/32 v14, 0x7a961bcc

    move/from16 v32, v0

    long-to-int v0, v14

    const v14, 0x45a666da

    xor-int/2addr v0, v14

    int-to-byte v0, v0

    const-wide/32 v14, 0x4d61b533

    move/from16 v33, v0

    long-to-int v0, v14

    const v14, 0x7a489d67

    xor-int/2addr v0, v14

    int-to-byte v0, v0

    const-wide/32 v14, 0x1a5c8d3d

    move/from16 v34, v0

    long-to-int v0, v14

    const v14, 0x2da11b07

    xor-int/2addr v0, v14

    int-to-byte v0, v0

    const-wide/32 v14, 0x3105e90c

    move/from16 v35, v0

    long-to-int v0, v14

    const v14, 0x323b9673

    xor-int/2addr v0, v14

    int-to-byte v0, v0

    const-wide/32 v14, 0x68e42710

    move/from16 v36, v0

    long-to-int v0, v14

    const v14, 0x2a605709

    xor-int/2addr v0, v14

    int-to-byte v0, v0

    const-wide/32 v14, 0x5e0d7ced

    move/from16 v37, v0

    long-to-int v0, v14

    const v14, 0x78f7292f

    xor-int/2addr v0, v14

    int-to-byte v0, v0

    const-wide/32 v14, 0x71784888

    move/from16 v38, v0

    long-to-int v0, v14

    const v14, 0xbf5696c

    xor-int/2addr v0, v14

    int-to-byte v0, v0

    const-wide/32 v14, 0x2009f844

    move/from16 v39, v0

    long-to-int v0, v14

    const v14, 0x2bb3d41f

    xor-int/2addr v0, v14

    int-to-byte v0, v0

    const-wide/32 v14, 0x7a961bcc

    move/from16 v40, v0

    long-to-int v0, v14

    const v14, 0x390ee041

    xor-int/2addr v0, v14

    int-to-byte v0, v0

    const-wide/32 v14, 0x4d61b533

    move/from16 v41, v0

    long-to-int v0, v14

    const v14, 0x1568b353

    xor-int/2addr v0, v14

    int-to-byte v0, v0

    const-wide/32 v14, 0x1a5c8d3d

    long-to-int v15, v14

    const v14, 0x742aa6cc

    xor-int/2addr v14, v15

    int-to-byte v14, v14

    move/from16 v31, v0

    move v15, v1

    const-wide/32 v0, 0x3105e90c

    long-to-int v1, v0

    const v0, 0x5f4e27ae

    xor-int/2addr v0, v1

    int-to-byte v0, v0

    move/from16 v30, v0

    const-wide/32 v0, 0x68e42710

    long-to-int v1, v0

    const v0, 0x771edf8c

    xor-int/2addr v0, v1

    int-to-byte v0, v0

    move/from16 v29, v0

    const-wide/32 v0, 0x5e0d7ced

    long-to-int v1, v0

    const v0, 0xbc203d3

    xor-int/2addr v0, v1

    int-to-byte v0, v0

    move/from16 v27, v0

    const-wide/32 v0, 0x71784888

    long-to-int v1, v0

    const v0, 0x7e38b8f3

    xor-int/2addr v0, v1

    int-to-byte v0, v0

    move/from16 v28, v0

    const-wide/32 v0, 0x2009f844

    long-to-int v1, v0

    const v0, 0xba7b519

    xor-int/2addr v0, v1

    int-to-byte v0, v0

    move/from16 v21, v0

    const-wide/32 v0, 0x7a961bcc

    long-to-int v1, v0

    const v0, 0x27f761c2

    xor-int/2addr v0, v1

    int-to-byte v0, v0

    move/from16 v22, v0

    const-wide/32 v0, 0x4d61b533

    long-to-int v1, v0

    const v0, 0x26153bb7

    xor-int/2addr v0, v1

    int-to-byte v0, v0

    const/16 v1, 0x20

    .line 24
    new-array v1, v1, [B

    aput-byte v2, v1, v16

    aput-byte v5, v1, v24

    aput-byte v8, v1, v25

    aput-byte v11, v1, v26

    aput-byte v12, v1, v18

    aput-byte v32, v1, v17

    aput-byte v15, v1, v20

    aput-byte v9, v1, v23

    aput-byte v10, v1, v19

    const/16 v2, 0x9

    aput-byte v13, v1, v2

    const/16 v2, 0xa

    aput-byte v3, v1, v2

    const/16 v2, 0xb

    aput-byte v4, v1, v2

    const/16 v2, 0xc

    aput-byte v6, v1, v2

    const/16 v2, 0xd

    aput-byte v7, v1, v2

    const/16 v2, 0xe

    aput-byte v33, v1, v2

    const/16 v2, 0xf

    aput-byte v34, v1, v2

    const/16 v2, 0x10

    aput-byte v35, v1, v2

    const/16 v2, 0x11

    aput-byte v36, v1, v2

    const/16 v2, 0x12

    aput-byte v37, v1, v2

    const/16 v2, 0x13

    aput-byte v38, v1, v2

    const/16 v2, 0x14

    aput-byte v39, v1, v2

    const/16 v2, 0x15

    aput-byte v40, v1, v2

    const/16 v2, 0x16

    aput-byte v41, v1, v2

    const/16 v2, 0x17

    aput-byte v31, v1, v2

    const/16 v2, 0x18

    aput-byte v14, v1, v2

    const/16 v2, 0x19

    aput-byte v30, v1, v2

    const/16 v2, 0x1a

    aput-byte v29, v1, v2

    const/16 v2, 0x1b

    aput-byte v27, v1, v2

    const/16 v2, 0x1c

    aput-byte v28, v1, v2

    const/16 v2, 0x1d

    aput-byte v21, v1, v2

    const/16 v2, 0x1e

    aput-byte v22, v1, v2

    const/16 v2, 0x1f

    aput-byte v0, v1, v2

    invoke-static {v1}, Lmj/Dec;->a([B)Ljava/lang/String;

    move-result-object v0

    sput-object v0, Lmj/Screen;->TITLE:Ljava/lang/String;

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 9
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public hashCode()I
    .registers 4

    .line 63
    sget-object v0, Lmj/Screen;->a:[J

    const/4 v1, 0x5

    aget-wide v1, v0, v1

    long-to-int v0, v1

    const v1, 0x2009fc7c

    xor-int/2addr v0, v1

    return v0
.end method
