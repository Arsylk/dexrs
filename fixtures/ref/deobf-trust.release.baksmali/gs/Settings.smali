.class public Lgs/Settings;
.super Lgs/Bean;
.source "Settings.java"


# static fields
.field static K:[J


# instance fields
.field public host:Ljava/lang/String;

.field public port:I


# direct methods
.method static constructor <clinit>()V
    .registers 4

    const/4 v0, 0x3

    .line 10
    new-array v0, v0, [J

    sput-object v0, Lgs/Settings;->K:[J

    const/4 v1, 0x0

    const-wide/32 v2, 0x5be01ed0    # 7.61560004E-315

    .line 13
    aput-wide v2, v0, v1

    const/4 v1, 0x1

    const-wide/32 v2, 0x72e93379

    .line 14
    aput-wide v2, v0, v1

    const/4 v1, 0x2

    const-wide/32 v2, 0x5356301a

    .line 15
    aput-wide v2, v0, v1

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 9
    invoke-direct {p0}, Lgs/Bean;-><init>()V

    return-void
.end method
