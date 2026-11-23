.class public final Lt0;
.super Lg;
.source "r8-map-id-b26b19b476e95be215f0c9f7b2777af314c81f144691c3a22101da79eef04d74"


# instance fields
.field public d:Lu0;

.field public e:I

.field public synthetic f:Ljava/lang/Object;

.field public g:I


# virtual methods
.method public final g(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    iput-object p1, p0, Lt0;->f:Ljava/lang/Object;

    .line 2
    .line 3
    iget p1, p0, Lt0;->g:I

    .line 4
    .line 5
    const/high16 v0, -0x80000000

    .line 6
    .line 7
    or-int/2addr p1, v0

    .line 8
    iput p1, p0, Lt0;->g:I

    .line 9
    .line 10
    invoke-static {p0}, Lfx/kotlin/runtime/RuntimeKt;->lambdaParam(Lf;)Ljava/lang/Object;

    .line 11
    .line 12
    .line 13
    move-result-object p0

    .line 14
    return-object p0
.end method
