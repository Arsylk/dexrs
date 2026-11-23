.class public final Lb6;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# instance fields
.field public final synthetic a:B

.field public final b:Ljava/lang/String;


# direct methods
.method public synthetic constructor <init>(Ljava/lang/String;B)V
    .registers 3

    .line 1
    iput-byte p2, p0, Lb6;->a:B

    .line 2
    .line 3
    iput-object p1, p0, Lb6;->b:Ljava/lang/String;

    .line 4
    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 6
    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final a(Lu0;I)V
    .registers 6

    .line 1
    check-cast p1, Lx0;

    .line 2
    .line 3
    const v0, 0x7e3a0893

    .line 4
    .line 5
    .line 6
    invoke-virtual {p1, v0}, Lx0;->D(I)Lx0;

    .line 7
    .line 8
    .line 9
    invoke-virtual {p1, p0}, Lx0;->c(Ljava/lang/Object;)Z

    .line 10
    .line 11
    .line 12
    move-result v0

    .line 13
    const/4 v1, 0x2

    .line 14
    if-eqz v0, :cond_0

    .line 15
    .line 16
    const/4 v0, 0x4

    .line 17
    goto :goto_0

    .line 18
    :cond_0
    move v0, v1

    .line 19
    :goto_0
    or-int/2addr v0, p2

    .line 20
    and-int/lit8 v2, v0, 0x3

    .line 21
    .line 22
    if-ne v2, v1, :cond_1

    .line 23
    .line 24
    invoke-virtual {p1}, Lx0;->p()Z

    .line 25
    .line 26
    .line 27
    move-result v1

    .line 28
    if-eqz v1, :cond_1

    .line 29
    .line 30
    invoke-virtual {p1}, Lx0;->w()V

    .line 31
    .line 32
    .line 33
    goto :goto_1

    .line 34
    :cond_1
    shl-int/lit8 v1, v0, 0x3

    .line 35
    .line 36
    and-int/lit8 v1, v1, 0x70

    .line 37
    .line 38
    or-int/lit8 v1, v1, 0x6

    .line 39
    .line 40
    invoke-virtual {p0, p1, v1}, Lb6;->b(Lu0;I)V

    .line 41
    .line 42
    .line 43
    shl-int/lit8 v0, v0, 0x6

    .line 44
    .line 45
    and-int/lit16 v0, v0, 0x380

    .line 46
    .line 47
    or-int/lit8 v0, v0, 0x36

    .line 48
    .line 49
    invoke-virtual {p0, p1, v0}, Lb6;->c(Lu0;I)V

    .line 50
    .line 51
    .line 52
    :goto_1
    invoke-virtual {p1}, Lx0;->k()Lo5;

    .line 53
    .line 54
    .line 55
    move-result-object p1

    .line 56
    if-eqz p1, :cond_2

    .line 57
    .line 58
    new-instance v0, La6;

    .line 59
    .line 60
    const/4 v1, 0x0

    .line 61
    invoke-direct {v0, p0, p2, v1}, La6;-><init>(Lb6;IB)V

    .line 62
    .line 63
    .line 64
    iput-object v0, p1, Lo5;->d:Lu1;

    .line 65
    .line 66
    :cond_2
    return-void
.end method

.method public final b(Lu0;I)V
    .registers 5

    .line 1
    check-cast p1, Lx0;

    .line 2
    .line 3
    const v0, -0x7a252663

    .line 4
    .line 5
    .line 6
    invoke-virtual {p1, v0}, Lx0;->D(I)Lx0;

    .line 7
    .line 8
    .line 9
    invoke-virtual {p1, p0}, Lx0;->c(Ljava/lang/Object;)Z

    .line 10
    .line 11
    .line 12
    move-result v0

    .line 13
    if-eqz v0, :cond_0

    .line 14
    .line 15
    const/16 v0, 0x20

    .line 16
    .line 17
    goto :goto_0

    .line 18
    :cond_0
    const/16 v0, 0x10

    .line 19
    .line 20
    :goto_0
    or-int/2addr v0, p2

    .line 21
    and-int/lit8 v0, v0, 0x13

    .line 22
    .line 23
    const/16 v1, 0x12

    .line 24
    .line 25
    if-ne v0, v1, :cond_1

    .line 26
    .line 27
    invoke-virtual {p1}, Lx0;->p()Z

    .line 28
    .line 29
    .line 30
    move-result v0

    .line 31
    if-eqz v0, :cond_1

    .line 32
    .line 33
    invoke-virtual {p1}, Lx0;->w()V

    .line 34
    .line 35
    .line 36
    goto :goto_1

    .line 37
    :cond_1
    invoke-virtual {p1}, Lx0;->u()Ljava/lang/Object;

    .line 38
    .line 39
    .line 40
    move-result-object v0

    .line 41
    sget-object v1, Lt0;->a:Ld1;

    .line 42
    .line 43
    if-ne v0, v1, :cond_2

    .line 44
    .line 45
    const-string v0, "h1"

    .line 46
    .line 47
    invoke-virtual {p1, v0}, Lx0;->I(Ljava/lang/Object;)V

    .line 48
    .line 49
    .line 50
    :cond_2
    check-cast v0, Ljava/lang/String;

    .line 51
    .line 52
    new-instance v1, Ljava/lang/StringBuilder;

    .line 53
    .line 54
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    .line 55
    .line 56
    .line 57
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 58
    .line 59
    .line 60
    const-string v0, " "

    .line 61
    .line 62
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 63
    .line 64
    .line 65
    iget-object v0, p0, Lb6;->b:Ljava/lang/String;

    .line 66
    .line 67
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 68
    .line 69
    .line 70
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 71
    .line 72
    .line 73
    move-result-object v0

    .line 74
    const/4 v1, 0x0

    .line 75
    invoke-static {v0, p1, v1}, Lfx/kotlin/compose/ComposeKt;->Text(Ljava/lang/String;Lu0;I)V

    .line 76
    .line 77
    .line 78
    :goto_1
    invoke-virtual {p1}, Lx0;->k()Lo5;

    .line 79
    .line 80
    .line 81
    move-result-object p1

    .line 82
    if-eqz p1, :cond_3

    .line 83
    .line 84
    new-instance v0, La6;

    .line 85
    .line 86
    const/4 v1, 0x1

    .line 87
    invoke-direct {v0, p0, p2, v1}, La6;-><init>(Lb6;IB)V

    .line 88
    .line 89
    .line 90
    iput-object v0, p1, Lo5;->d:Lu1;

    .line 91
    .line 92
    :cond_3
    return-void
.end method

.method public final c(Lu0;I)V
    .registers 6

    .line 1
    check-cast p1, Lx0;

    .line 2
    .line 3
    const v0, 0x3b0db26d

    .line 4
    .line 5
    .line 6
    invoke-virtual {p1, v0}, Lx0;->D(I)Lx0;

    .line 7
    .line 8
    .line 9
    invoke-virtual {p1, p0}, Lx0;->c(Ljava/lang/Object;)Z

    .line 10
    .line 11
    .line 12
    move-result v0

    .line 13
    if-eqz v0, :cond_0

    .line 14
    .line 15
    const/16 v0, 0x100

    .line 16
    .line 17
    goto :goto_0

    .line 18
    :cond_0
    const/16 v0, 0x80

    .line 19
    .line 20
    :goto_0
    or-int/2addr v0, p2

    .line 21
    and-int/lit16 v0, v0, 0x93

    .line 22
    .line 23
    const/16 v1, 0x92

    .line 24
    .line 25
    if-ne v0, v1, :cond_1

    .line 26
    .line 27
    invoke-virtual {p1}, Lx0;->p()Z

    .line 28
    .line 29
    .line 30
    move-result v0

    .line 31
    if-eqz v0, :cond_1

    .line 32
    .line 33
    invoke-virtual {p1}, Lx0;->w()V

    .line 34
    .line 35
    .line 36
    goto :goto_1

    .line 37
    :cond_1
    invoke-virtual {p1}, Lx0;->u()Ljava/lang/Object;

    .line 38
    .line 39
    .line 40
    move-result-object v0

    .line 41
    sget-object v1, Lt0;->a:Ld1;

    .line 42
    .line 43
    if-ne v0, v1, :cond_2

    .line 44
    .line 45
    const/4 v0, 0x6

    .line 46
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 47
    .line 48
    .line 49
    move-result-object v0

    .line 50
    invoke-virtual {p1, v0}, Lx0;->I(Ljava/lang/Object;)V

    .line 51
    .line 52
    .line 53
    :cond_2
    check-cast v0, Ljava/lang/Number;

    .line 54
    .line 55
    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    .line 56
    .line 57
    .line 58
    move-result v0

    .line 59
    new-instance v1, Ljava/lang/StringBuilder;

    .line 60
    .line 61
    const-string v2, "row "

    .line 62
    .line 63
    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 64
    .line 65
    .line 66
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 67
    .line 68
    .line 69
    const-string v0, " "

    .line 70
    .line 71
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 72
    .line 73
    .line 74
    iget-object v0, p0, Lb6;->b:Ljava/lang/String;

    .line 75
    .line 76
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 77
    .line 78
    .line 79
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 80
    .line 81
    .line 82
    move-result-object v0

    .line 83
    const/4 v1, 0x0

    .line 84
    invoke-static {v0, p1, v1}, Lfx/kotlin/compose/ComposeKt;->Text(Ljava/lang/String;Lu0;I)V

    .line 85
    .line 86
    .line 87
    :goto_1
    invoke-virtual {p1}, Lx0;->k()Lo5;

    .line 88
    .line 89
    .line 90
    move-result-object p1

    .line 91
    if-eqz p1, :cond_3

    .line 92
    .line 93
    new-instance v0, La6;

    .line 94
    .line 95
    const/4 v1, 0x2

    .line 96
    invoke-direct {v0, p0, p2, v1}, La6;-><init>(Lb6;IB)V

    .line 97
    .line 98
    .line 99
    iput-object v0, p1, Lo5;->d:Lu1;

    .line 100
    .line 101
    :cond_3
    return-void
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 1
    iget-byte v0, p0, Lb6;->a:B

    .line 2
    .line 3
    packed-switch v0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    invoke-super {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    .line 7
    .line 8
    .line 9
    move-result-object p0

    .line 10
    return-object p0

    .line 11
    :pswitch_0
    new-instance v0, Ljava/lang/StringBuilder;

    .line 12
    .line 13
    const-string v1, "<"

    .line 14
    .line 15
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 16
    .line 17
    .line 18
    iget-object p0, p0, Lb6;->b:Ljava/lang/String;

    .line 19
    .line 20
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 21
    .line 22
    .line 23
    const/16 p0, 0x3e

    .line 24
    .line 25
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 26
    .line 27
    .line 28
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 29
    .line 30
    .line 31
    move-result-object p0

    .line 32
    return-object p0

    .line 33
    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_0
    .end packed-switch
.end method
