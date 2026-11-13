.class public final Lat/Node;
.super Ljava/lang/Object;
.source "Node.java"


# static fields
.field static K:[J


# instance fields
.field volatile state:Ljava/lang/Object;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 6
    const/4 v0, 0x2

    new-array v0, v0, [J

    sput-object v0, Lat/Node;->K:[J

    .line 9
    sget-object v0, Lat/Node;->K:[J

    const/4 v1, 0x0

    const-wide/32 v2, 0x5396125b    # 6.928500074E-315

    aput-wide v2, v0, v1

    .line 10
    sget-object v0, Lat/Node;->K:[J

    const/4 v1, 0x1

    const-wide/32 v2, 0x574a177

    aput-wide v2, v0, v1

    .line 11
    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method
