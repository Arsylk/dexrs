.class public final synthetic Lr0;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Lu1;


# instance fields
.field public final synthetic a:B

.field public final synthetic b:Ljava/lang/Object;

.field public final synthetic c:I

.field public final synthetic d:I


# direct methods
.method public synthetic constructor <init>(ILjava/lang/String;I)V
    .registers 5

    .line 1
    const/4 v0, 0x2

    .line 2
    iput-byte v0, p0, Lr0;->a:B

    .line 3
    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 5
    .line 6
    .line 7
    iput p1, p0, Lr0;->c:I

    .line 8
    .line 9
    iput-object p2, p0, Lr0;->b:Ljava/lang/Object;

    .line 10
    .line 11
    iput p3, p0, Lr0;->d:I

    .line 12
    .line 13
    return-void
.end method

.method public synthetic constructor <init>(Ljava/util/List;IIB)V
    .registers 5

    .line 14
    iput-byte p4, p0, Lr0;->a:B

    iput-object p1, p0, Lr0;->b:Ljava/lang/Object;

    iput p2, p0, Lr0;->c:I

    iput p3, p0, Lr0;->d:I

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 6

    .line 1
    iget-byte v0, p0, Lr0;->a:B

    .line 2
    .line 3
    iget v1, p0, Lr0;->d:I

    .line 4
    .line 5
    iget-object v2, p0, Lr0;->b:Ljava/lang/Object;

    .line 6
    .line 7
    iget p0, p0, Lr0;->c:I

    .line 8
    .line 9
    packed-switch v0, :pswitch_data_0

    .line 10
    .line 11
    .line 12
    check-cast v2, Ljava/lang/String;

    .line 13
    .line 14
    check-cast p1, Lu0;

    .line 15
    .line 16
    check-cast p2, Ljava/lang/Integer;

    .line 17
    .line 18
    or-int/lit8 v1, v1, 0x1

    .line 19
    .line 20
    invoke-static {v1}, Lk7;->j(I)I

    .line 21
    .line 22
    .line 23
    move-result p2

    .line 24
    invoke-static {p0, v2, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Remembers(ILjava/lang/String;Lu0;I)V

    .line 25
    .line 26
    .line 27
    sget-object p0, Ld1;->k:Ld1;

    .line 28
    .line 29
    return-object p0

    .line 30
    :pswitch_0
    check-cast v2, Ljava/util/List;

    .line 31
    .line 32
    check-cast p1, Lu0;

    .line 33
    .line 34
    check-cast p2, Ljava/lang/Integer;

    .line 35
    .line 36
    or-int/lit8 v1, v1, 0x1

    .line 37
    .line 38
    invoke-static {v1}, Lk7;->j(I)I

    .line 39
    .line 40
    .line 41
    move-result p2

    .line 42
    invoke-static {v2, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->KeyReturn(Ljava/util/List;ILu0;I)V

    .line 43
    .line 44
    .line 45
    sget-object p0, Ld1;->k:Ld1;

    .line 46
    .line 47
    return-object p0

    .line 48
    :pswitch_1
    check-cast v2, Ljava/util/List;

    .line 49
    .line 50
    check-cast p1, Lu0;

    .line 51
    .line 52
    check-cast p2, Ljava/lang/Integer;

    .line 53
    .line 54
    or-int/lit8 v1, v1, 0x1

    .line 55
    .line 56
    invoke-static {v1}, Lk7;->j(I)I

    .line 57
    .line 58
    .line 59
    move-result p2

    .line 60
    invoke-static {v2, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->KeyReturn(Ljava/util/List;ILu0;I)V

    .line 61
    .line 62
    .line 63
    sget-object p0, Ld1;->k:Ld1;

    .line 64
    .line 65
    return-object p0

    .line 66
    nop

    .line 67
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
