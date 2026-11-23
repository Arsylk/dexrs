.class public final Lq2;
.super Lg1;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# instance fields
.field public e:Ljava/util/List;

.field public f:Lg7;

.field public g:I

.field public synthetic h:Ljava/lang/Object;

.field public i:I


# virtual methods
.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    iput-object p1, p0, Lq2;->h:Ljava/lang/Object;

    .line 2
    .line 3
    iget p1, p0, Lq2;->i:I

    .line 4
    .line 5
    const/high16 v0, -0x80000000

    .line 6
    .line 7
    or-int/2addr p1, v0

    .line 8
    iput p1, p0, Lq2;->i:I

    .line 9
    .line 10
    invoke-static {p0}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->flows(Lf1;)Ljava/lang/Object;

    .line 11
    .line 12
    .line 13
    move-result-object p0

    .line 14
    return-object p0
.end method
