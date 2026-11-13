.class public final Lpb/Use;
.super Ljava/lang/Object;
.source "Use.java"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 6
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 7
    return-void
.end method

.method public static limit()I
    .registers 3

    .line 11
    sget-object v0, Lpb/Msg;->K:[J

    const/4 v1, 0x1

    aget-wide v1, v0, v1

    long-to-int v0, v1

    const v1, 0x3acda75d

    xor-int/2addr v0, v1

    return v0
.end method

.method public static window()I
    .registers 3

    .line 16
    sget-object v0, Lpb/Wire;->K:[J

    const/4 v1, 0x0

    aget-wide v1, v0, v1

    long-to-int v0, v1

    const v1, 0x3cdaf0a8

    xor-int/2addr v0, v1

    return v0
.end method
