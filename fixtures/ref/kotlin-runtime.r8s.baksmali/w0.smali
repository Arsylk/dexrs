.class public final Lw0;
.super Lg;
.source "r8-map-id-8c074b789b7d2bfb16a7197b0d1113ef9fd18f3f9cbf097ae645cffd76a73e8a"


# instance fields
.field public d:B

.field public e:I

.field public f:I

.field public synthetic g:Ljava/lang/Object;

.field public h:I


# virtual methods
.method public final g(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    iput-object p1, p0, Lw0;->g:Ljava/lang/Object;

    .line 2
    .line 3
    iget p1, p0, Lw0;->h:I

    .line 4
    .line 5
    const/high16 v0, -0x80000000

    .line 6
    .line 7
    or-int/2addr p1, v0

    .line 8
    iput p1, p0, Lw0;->h:I

    .line 9
    .line 10
    invoke-static {p0}, Lfx/kotlin/runtime/RuntimeKt;->retried(Lf;)Ljava/lang/Object;

    .line 11
    .line 12
    .line 13
    move-result-object p0

    .line 14
    return-object p0
.end method
