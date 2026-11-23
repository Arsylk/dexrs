.class public final Lx0;
.super Lg;
.source "r8-map-id-b26b19b476e95be215f0c9f7b2777af314c81f144691c3a22101da79eef04d74"


# instance fields
.field public d:I

.field public e:I

.field public f:Lr;

.field public synthetic g:Ljava/lang/Object;

.field public h:I


# virtual methods
.method public final g(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    iput-object p1, p0, Lx0;->g:Ljava/lang/Object;

    .line 2
    .line 3
    iget p1, p0, Lx0;->h:I

    .line 4
    .line 5
    const/high16 v0, -0x80000000

    .line 6
    .line 7
    or-int/2addr p1, v0

    .line 8
    iput p1, p0, Lx0;->h:I

    .line 9
    .line 10
    const/4 p1, 0x0

    .line 11
    const/4 v0, 0x0

    .line 12
    invoke-static {p1, v0, p0}, Lfx/kotlin/runtime/RuntimeKt;->retry(ILr;Lf;)Ljava/lang/Object;

    .line 13
    .line 14
    .line 15
    move-result-object p0

    .line 16
    return-object p0
.end method
