.class public final Lf3;
.super Lg4;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# static fields
.field public static final e:Lf3;


# instance fields
.field public d:Lv1;


# direct methods
.method static constructor <clinit>()V
    .registers 7

    .line 1
    new-instance v0, Lf3;

    .line 2
    .line 3
    sget v2, Lr8;->c:I

    .line 4
    .line 5
    sget v3, Lr8;->d:I

    .line 6
    .line 7
    sget-wide v4, Lr8;->e:J

    .line 8
    .line 9
    sget-object v6, Lr8;->a:Ljava/lang/String;

    .line 10
    .line 11
    invoke-direct {v0}, Lo1;-><init>()V

    .line 12
    .line 13
    .line 14
    new-instance v1, Lv1;

    .line 15
    .line 16
    invoke-direct/range {v1 .. v6}, Lv1;-><init>(IIJLjava/lang/String;)V

    .line 17
    .line 18
    .line 19
    iput-object v1, v0, Lf3;->d:Lv1;

    .line 20
    .line 21
    sput-object v0, Lf3;->e:Lf3;

    .line 22
    .line 23
    return-void
.end method


# virtual methods
.method public final close()V
    .registers 2

    .line 1
    new-instance p0, Ljava/lang/UnsupportedOperationException;

    .line 2
    .line 3
    const-string v0, "Dispatchers.Default cannot be closed"

    .line 4
    .line 5
    invoke-direct {p0, v0}, Ljava/lang/UnsupportedOperationException;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    throw p0
.end method

.method public final h(Ll1;Lm3;)V
    .registers 3

    .line 1
    iget-object p0, p0, Lf3;->d:Lv1;

    .line 2
    .line 3
    const/4 p1, 0x6

    .line 4
    invoke-static {p0, p2, p1}, Lv1;->b(Lv1;Ljava/lang/Runnable;I)V

    .line 5
    .line 6
    .line 7
    return-void
.end method

.method public final i(Ll1;Lk3;)V
    .registers 3

    .line 1
    iget-object p0, p0, Lf3;->d:Lv1;

    .line 2
    .line 3
    const/4 p1, 0x2

    .line 4
    invoke-static {p0, p2, p1}, Lv1;->b(Lv1;Ljava/lang/Runnable;I)V

    .line 5
    .line 6
    .line 7
    return-void
.end method

.method public final toString()Ljava/lang/String;
    .registers 1

    .line 1
    const-string p0, "Dispatchers.Default"

    .line 2
    .line 3
    return-object p0
.end method
