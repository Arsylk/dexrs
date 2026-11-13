# A protobuf-lite message: an instance field Unsafe writes, and a static table.
.class public final Lu/Msg;
.super Ljava/lang/Object;

.field private value_:Ljava/lang/Object;
.field static final TAB:[I
.field static final W:J

.method static constructor <clinit>()V
    .registers 2
    const/4 v0, 0x2
    new-array v0, v0, [I
    fill-array-data v0, :d
    sput-object v0, Lu/Msg;->TAB:[I
    const-wide/16 v0, 0x2a
    sput-wide v0, Lu/Msg;->W:J
    return-void
    :d
    .array-data 4
        0x4
        0x5
    .end array-data
.end method
