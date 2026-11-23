.class public final Ln7;
.super Lf6;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# instance fields
.field public final f:Lg6;


# direct methods
.method public constructor <init>(Lg6;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Lo6;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Ln7;->f:Lg6;

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final m()Z
    .registers 1

    .line 1
    const/4 p0, 0x0

    .line 2
    return p0
.end method

.method public final n(Ljava/lang/Throwable;)V
    .registers 3

    .line 1
    invoke-virtual {p0}, Lf6;->l()Lj6;

    .line 2
    .line 3
    .line 4
    move-result-object p1

    .line 5
    invoke-virtual {p1}, Lj6;->C()Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object p1

    .line 9
    sget-boolean v0, La3;->a:Z

    .line 10
    .line 11
    instance-of v0, p1, La1;

    .line 12
    .line 13
    iget-object p0, p0, Ln7;->f:Lg6;

    .line 14
    .line 15
    if-eqz v0, :cond_0

    .line 16
    .line 17
    check-cast p1, La1;

    .line 18
    .line 19
    iget-object p1, p1, La1;->a:Ljava/lang/Throwable;

    .line 20
    .line 21
    invoke-static {p1}, Lw5;->c(Ljava/lang/Throwable;)Ll7;

    .line 22
    .line 23
    .line 24
    move-result-object p1

    .line 25
    invoke-virtual {p0, p1}, Lz;->j(Ljava/lang/Object;)V

    .line 26
    .line 27
    .line 28
    return-void

    .line 29
    :cond_0
    invoke-static {p1}, Ly8;->n(Ljava/lang/Object;)Ljava/lang/Object;

    .line 30
    .line 31
    .line 32
    move-result-object p1

    .line 33
    invoke-virtual {p0, p1}, Lz;->j(Ljava/lang/Object;)V

    .line 34
    .line 35
    .line 36
    return-void
.end method
