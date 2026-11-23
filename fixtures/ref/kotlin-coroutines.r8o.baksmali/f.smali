.class public final Lf;
.super Ld;
.source "r8-map-id-3a9608421780c6214a00d293461f042fc8e04e74ab211a8b734684faa6908310"


# instance fields
.field public d:I

.field public e:I

.field public f:Lc0;

.field public synthetic g:Ljava/lang/Object;

.field public h:I


# virtual methods
.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    iput-object p1, p0, Lf;->g:Ljava/lang/Object;

    .line 2
    .line 3
    iget p1, p0, Lf;->h:I

    .line 4
    .line 5
    const/high16 v0, -0x80000000

    .line 6
    .line 7
    or-int/2addr p1, v0

    .line 8
    iput p1, p0, Lf;->h:I

    .line 9
    .line 10
    const/4 p1, 0x0

    .line 11
    const/4 v0, 0x0

    .line 12
    invoke-static {p1, v0, p0}, Lfx/kotlin/coroutines/CoroutinesKt;->applySuspend(ILc0;Lc;)Ljava/lang/Object;

    .line 13
    .line 14
    .line 15
    move-result-object p0

    .line 16
    return-object p0
.end method
