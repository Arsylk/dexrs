.class public final Le;
.super Lg1;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"


# instance fields
.field public e:Lp7;

.field public synthetic f:Ljava/lang/Object;

.field public final synthetic g:Lp2;

.field public h:I


# direct methods
.method public constructor <init>(Lp2;Lg1;)V
    .registers 3

    .line 1
    iput-object p1, p0, Le;->g:Lp2;

    .line 2
    .line 3
    invoke-direct {p0, p2}, Lg1;-><init>(Lf1;)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    iput-object p1, p0, Le;->f:Ljava/lang/Object;

    .line 2
    .line 3
    iget p1, p0, Le;->h:I

    .line 4
    .line 5
    const/high16 v0, -0x80000000

    .line 6
    .line 7
    or-int/2addr p1, v0

    .line 8
    iput p1, p0, Le;->h:I

    .line 9
    .line 10
    iget-object p1, p0, Le;->g:Lp2;

    .line 11
    .line 12
    const/4 v0, 0x0

    .line 13
    invoke-virtual {p1, v0, p0}, Lp2;->b(Lj4;Lg1;)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    return-object p0
.end method
