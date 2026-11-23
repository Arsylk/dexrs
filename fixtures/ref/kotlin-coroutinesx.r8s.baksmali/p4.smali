.class public final Lp4;
.super Lg1;


# instance fields
.field public e:Lq4;

.field public synthetic f:Ljava/lang/Object;

.field public g:I

.field public final synthetic h:Lq4;

.field public i:Ljava/lang/Object;


# direct methods
.method public constructor <init>(Lq4;Lf1;)V
    .registers 3

    .line 1
    iput-object p1, p0, Lp4;->h:Lq4;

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
    iput-object p1, p0, Lp4;->f:Ljava/lang/Object;

    .line 2
    .line 3
    iget p1, p0, Lp4;->g:I

    .line 4
    .line 5
    const/high16 v0, -0x80000000

    .line 6
    .line 7
    or-int/2addr p1, v0

    .line 8
    iput p1, p0, Lp4;->g:I

    .line 9
    .line 10
    iget-object p1, p0, Lp4;->h:Lq4;

    .line 11
    .line 12
    const/4 v0, 0x0

    .line 13
    invoke-virtual {p1, v0, p0}, Lq4;->a(Ljava/lang/Object;Lf1;)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    return-object p0
.end method
