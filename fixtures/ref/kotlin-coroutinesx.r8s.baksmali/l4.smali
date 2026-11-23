.class public final Ll4;
.super Lg1;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"


# instance fields
.field public e:Ljava/lang/Object;

.field public synthetic f:Ljava/lang/Object;

.field public g:I


# virtual methods
.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    iput-object p1, p0, Ll4;->f:Ljava/lang/Object;

    .line 2
    .line 3
    iget p1, p0, Ll4;->g:I

    .line 4
    .line 5
    const/high16 v0, -0x80000000

    .line 6
    .line 7
    or-int/2addr p1, v0

    .line 8
    iput p1, p0, Ll4;->g:I

    .line 9
    .line 10
    const/4 p1, 0x0

    .line 11
    invoke-static {p1, p1, p1, p0}, Ly7;->c(Lj4;Ljava/lang/Object;Ljava/lang/Object;Lf1;)V

    .line 12
    .line 13
    .line 14
    sget-object p0, Lx1;->b:Lx1;

    .line 15
    .line 16
    return-object p0
.end method
