.class public final Lpb/Msg;
.super Ljava/lang/Object;
.source "Msg.java"


# static fields
.field static K:[J


# instance fields
.field name_:Ljava/lang/Object;

.field value_:Ljava/lang/Object;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 11
    const/4 v0, 0x2

    new-array v0, v0, [J

    sput-object v0, Lpb/Msg;->K:[J

    .line 14
    sget-object v0, Lpb/Msg;->K:[J

    const/4 v1, 0x0

    const-wide/32 v2, 0x3c86d454

    aput-wide v2, v0, v1

    .line 15
    sget-object v0, Lpb/Msg;->K:[J

    const/4 v1, 0x1

    const-wide/32 v2, 0x3acdb75d

    aput-wide v2, v0, v1

    .line 16
    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 10
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method
