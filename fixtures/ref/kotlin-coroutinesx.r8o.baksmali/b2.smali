.class public final Lb2;
.super Ln8;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lg5;


# instance fields
.field public final synthetic e:B

.field public synthetic f:I


# direct methods
.method public synthetic constructor <init>(ILf1;B)V
    .registers 4

    .line 1
    iput-byte p3, p0, Lb2;->e:B

    .line 2
    .line 3
    iput p1, p0, Lb2;->f:I

    .line 4
    .line 5
    invoke-direct {p0, p2}, Lg1;-><init>(Lf1;)V

    .line 6
    .line 7
    .line 8
    return-void
.end method

.method public synthetic constructor <init>(Lf1;B)V
    .registers 3

    .line 9
    iput-byte p2, p0, Lb2;->e:B

    invoke-direct {p0, p1}, Lg1;-><init>(Lf1;)V

    return-void
.end method


# virtual methods
.method public final c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    iget-byte v0, p0, Lb2;->e:B

    .line 2
    .line 3
    sget-object v1, Lc9;->a:Lc9;

    .line 4
    .line 5
    packed-switch v0, :pswitch_data_0

    .line 6
    .line 7
    .line 8
    check-cast p1, Ljava/lang/Number;

    .line 9
    .line 10
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 11
    .line 12
    .line 13
    move-result p1

    .line 14
    check-cast p2, Lf1;

    .line 15
    .line 16
    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 17
    .line 18
    .line 19
    move-result-object p1

    .line 20
    invoke-virtual {p0, p2, p1}, Lb2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 21
    .line 22
    .line 23
    move-result-object p0

    .line 24
    check-cast p0, Lb2;

    .line 25
    .line 26
    invoke-virtual {p0, v1}, Lb2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 27
    .line 28
    .line 29
    move-result-object p0

    .line 30
    return-object p0

    .line 31
    :pswitch_0
    check-cast p1, Lw1;

    .line 32
    .line 33
    check-cast p2, Lf1;

    .line 34
    .line 35
    invoke-virtual {p0, p2, p1}, Lb2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 36
    .line 37
    .line 38
    move-result-object p0

    .line 39
    check-cast p0, Lb2;

    .line 40
    .line 41
    invoke-virtual {p0, v1}, Lb2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 42
    .line 43
    .line 44
    move-result-object p0

    .line 45
    return-object p0

    .line 46
    :pswitch_1
    check-cast p1, Ljava/lang/Number;

    .line 47
    .line 48
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 49
    .line 50
    .line 51
    move-result p1

    .line 52
    check-cast p2, Lf1;

    .line 53
    .line 54
    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 55
    .line 56
    .line 57
    move-result-object p1

    .line 58
    invoke-virtual {p0, p2, p1}, Lb2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 59
    .line 60
    .line 61
    move-result-object p0

    .line 62
    check-cast p0, Lb2;

    .line 63
    .line 64
    invoke-virtual {p0, v1}, Lb2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 65
    .line 66
    .line 67
    move-result-object p0

    .line 68
    return-object p0

    .line 69
    :pswitch_2
    check-cast p1, Lw1;

    .line 70
    .line 71
    check-cast p2, Lf1;

    .line 72
    .line 73
    invoke-virtual {p0, p2, p1}, Lb2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 74
    .line 75
    .line 76
    move-result-object p0

    .line 77
    check-cast p0, Lb2;

    .line 78
    .line 79
    invoke-virtual {p0, v1}, Lb2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 80
    .line 81
    .line 82
    move-result-object p0

    .line 83
    return-object p0

    .line 84
    nop

    .line 85
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final e(Lf1;Ljava/lang/Object;)Lf1;
    .registers 4

    .line 1
    iget-byte v0, p0, Lb2;->e:B

    .line 2
    .line 3
    packed-switch v0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    new-instance p0, Lb2;

    .line 7
    .line 8
    const/4 v0, 0x3

    .line 9
    invoke-direct {p0, p1, v0}, Lb2;-><init>(Lf1;B)V

    .line 10
    .line 11
    .line 12
    check-cast p2, Ljava/lang/Number;

    .line 13
    .line 14
    invoke-virtual {p2}, Ljava/lang/Number;->intValue()I

    .line 15
    .line 16
    .line 17
    move-result p1

    .line 18
    iput p1, p0, Lb2;->f:I

    .line 19
    .line 20
    return-object p0

    .line 21
    :pswitch_0
    new-instance p2, Lb2;

    .line 22
    .line 23
    iget p0, p0, Lb2;->f:I

    .line 24
    .line 25
    const/4 v0, 0x2

    .line 26
    invoke-direct {p2, p0, p1, v0}, Lb2;-><init>(ILf1;B)V

    .line 27
    .line 28
    .line 29
    return-object p2

    .line 30
    :pswitch_1
    new-instance p0, Lb2;

    .line 31
    .line 32
    const/4 v0, 0x1

    .line 33
    invoke-direct {p0, p1, v0}, Lb2;-><init>(Lf1;B)V

    .line 34
    .line 35
    .line 36
    check-cast p2, Ljava/lang/Number;

    .line 37
    .line 38
    invoke-virtual {p2}, Ljava/lang/Number;->intValue()I

    .line 39
    .line 40
    .line 41
    move-result p1

    .line 42
    iput p1, p0, Lb2;->f:I

    .line 43
    .line 44
    return-object p0

    .line 45
    :pswitch_2
    new-instance p2, Lb2;

    .line 46
    .line 47
    iget p0, p0, Lb2;->f:I

    .line 48
    .line 49
    const/4 v0, 0x0

    .line 50
    invoke-direct {p2, p0, p1, v0}, Lb2;-><init>(ILf1;B)V

    .line 51
    .line 52
    .line 53
    return-object p2

    .line 54
    nop

    .line 55
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    iget-byte v0, p0, Lb2;->e:B

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    const/4 v2, 0x1

    .line 5
    packed-switch v0, :pswitch_data_0

    .line 6
    .line 7
    .line 8
    iget p0, p0, Lb2;->f:I

    .line 9
    .line 10
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 11
    .line 12
    .line 13
    const/4 p1, 0x3

    .line 14
    if-lt p0, p1, :cond_0

    .line 15
    .line 16
    move v1, v2

    .line 17
    :cond_0
    invoke-static {v1}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;

    .line 18
    .line 19
    .line 20
    move-result-object p0

    .line 21
    return-object p0

    .line 22
    :pswitch_0
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 23
    .line 24
    .line 25
    iget p0, p0, Lb2;->f:I

    .line 26
    .line 27
    shl-int/2addr p0, v2

    .line 28
    new-instance p1, Ljava/lang/Integer;

    .line 29
    .line 30
    invoke-direct {p1, p0}, Ljava/lang/Integer;-><init>(I)V

    .line 31
    .line 32
    .line 33
    return-object p1

    .line 34
    :pswitch_1
    iget p0, p0, Lb2;->f:I

    .line 35
    .line 36
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 37
    .line 38
    .line 39
    if-le p0, v2, :cond_1

    .line 40
    .line 41
    move v1, v2

    .line 42
    :cond_1
    invoke-static {v1}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;

    .line 43
    .line 44
    .line 45
    move-result-object p0

    .line 46
    return-object p0

    .line 47
    :pswitch_2
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 48
    .line 49
    .line 50
    iget p0, p0, Lb2;->f:I

    .line 51
    .line 52
    mul-int/2addr p0, p0

    .line 53
    new-instance p1, Ljava/lang/Integer;

    .line 54
    .line 55
    invoke-direct {p1, p0}, Ljava/lang/Integer;-><init>(I)V

    .line 56
    .line 57
    .line 58
    return-object p1

    .line 59
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
