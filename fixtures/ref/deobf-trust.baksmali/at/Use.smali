.class public final Lat/Use;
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

.method public static retries()I
    .registers 3

    .line 11
    sget-object v0, Lat/Node;->K:[J

    const/4 v1, 0x0

    aget-wide v1, v0, v1

    long-to-int v0, v1

    const v1, 0x53961594

    xor-int/2addr v0, v1

    return v0
.end method
