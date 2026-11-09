.class public final Lr8/KD;
.super Ljava/lang/Object;

# A Kotlin `$default` constructor (mobywatel BitmapPainter(n3.b2, long, long, int,
# DefaultConstructorMarker)): each defaulted parameter computed in turn before this(..), by
# statements (the calls run in an order no single expression keeps).

.field public final a:J
.field public final b:J

.method public constructor <init>(Ljava/lang/String;JJ)V
    .registers 6
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-wide p2, p0, Lr8/KD;->a:J
    iput-wide p4, p0, Lr8/KD;->b:J
    return-void
.end method

.method public synthetic constructor <init>(Ljava/lang/String;JJILr8/KDM;)V
    .registers 14
    and-int/lit8 v0, p6, 0x2
    if-eqz v0, :skip1
    invoke-static {}, Lr8/KD;->now()J
    move-result-wide v2
    invoke-virtual {p1}, Ljava/lang/String;->hashCode()I
    move-result v0
    int-to-long v4, v0
    add-long p2, v4, v2
    :skip1
    and-int/lit8 v0, p6, 0x4
    if-eqz v0, :skip2
    invoke-virtual {p1}, Ljava/lang/String;->length()I
    move-result v0
    invoke-virtual {p1}, Ljava/lang/String;->hashCode()I
    move-result v1
    add-int v0, v1, v0
    int-to-long p4, v0
    :skip2
    invoke-direct/range {p0 .. p5}, Lr8/KD;-><init>(Ljava/lang/String;JJ)V
    return-void
.end method

.method public static now()J
    .registers 2
    const-wide/16 v0, 0x7
    return-wide v0
.end method
