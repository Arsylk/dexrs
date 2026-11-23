.class public final Ln1;
.super Ljava/lang/Object;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lk1;


# instance fields
.field public final b:Lc5;

.field public final c:Lk1;


# direct methods
.method public constructor <init>(Lk1;Lc5;)V
    .registers 3

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 5
    .line 6
    .line 7
    iput-object p2, p0, Ln1;->b:Lc5;

    .line 8
    .line 9
    instance-of p2, p1, Ln1;

    .line 10
    .line 11
    if-eqz p2, :cond_0

    .line 12
    .line 13
    check-cast p1, Ln1;

    .line 14
    .line 15
    iget-object p1, p1, Ln1;->c:Lk1;

    .line 16
    .line 17
    :cond_0
    iput-object p1, p0, Ln1;->c:Lk1;

    .line 18
    .line 19
    return-void
.end method


# virtual methods
.method public final a(Lo1;)Lj1;
    .registers 2

    .line 1
    iget-object p0, p0, Ln1;->b:Lc5;

    .line 2
    .line 3
    invoke-interface {p0, p1}, Lc5;->d(Ljava/lang/Object;)Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object p0

    .line 7
    check-cast p0, Lj1;

    .line 8
    .line 9
    return-object p0
.end method
