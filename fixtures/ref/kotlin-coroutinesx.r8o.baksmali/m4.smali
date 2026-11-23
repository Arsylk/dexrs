.class public final Lm4;
.super Lg1;


# instance fields
.field public synthetic e:Ljava/lang/Object;

.field public f:I

.field public final synthetic g:Ll2;

.field public h:Ljava/lang/Object;


# direct methods
.method public constructor <init>(Ll2;Lg1;)V
    .registers 3

    .line 1
    iput-object p1, p0, Lm4;->g:Ll2;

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
    iput-object p1, p0, Lm4;->e:Ljava/lang/Object;

    .line 2
    .line 3
    iget p1, p0, Lm4;->f:I

    .line 4
    .line 5
    const/high16 v0, -0x80000000

    .line 6
    .line 7
    or-int/2addr p1, v0

    .line 8
    iput p1, p0, Lm4;->f:I

    .line 9
    .line 10
    iget-object p1, p0, Lm4;->g:Ll2;

    .line 11
    .line 12
    const/4 v0, 0x0

    .line 13
    invoke-virtual {p1, v0, p0}, Ll2;->b(Lj4;Lg1;)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    return-object p0
.end method
