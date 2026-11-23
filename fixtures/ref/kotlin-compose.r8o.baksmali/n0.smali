.class public final synthetic Ln0;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Lu1;


# instance fields
.field public final synthetic a:I

.field public final synthetic b:I

.field public final synthetic c:I

.field public final synthetic d:I

.field public final synthetic e:I

.field public final synthetic f:I

.field public final synthetic g:I

.field public final synthetic h:I

.field public final synthetic i:I

.field public final synthetic j:I

.field public final synthetic k:I

.field public final synthetic l:I

.field public final synthetic m:I

.field public final synthetic n:I


# direct methods
.method public synthetic constructor <init>(IIIIIIIIIIIIII)V
    .registers 15

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Ln0;->a:I

    iput p2, p0, Ln0;->b:I

    iput p3, p0, Ln0;->c:I

    iput p4, p0, Ln0;->d:I

    iput p5, p0, Ln0;->e:I

    iput p6, p0, Ln0;->f:I

    iput p7, p0, Ln0;->g:I

    iput p8, p0, Ln0;->h:I

    iput p9, p0, Ln0;->i:I

    iput p10, p0, Ln0;->j:I

    iput p11, p0, Ln0;->k:I

    iput p12, p0, Ln0;->l:I

    iput p13, p0, Ln0;->m:I

    iput p14, p0, Ln0;->n:I

    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 19

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v12, p1

    .line 4
    .line 5
    check-cast v12, Lu0;

    .line 6
    .line 7
    move-object/from16 v1, p2

    .line 8
    .line 9
    check-cast v1, Ljava/lang/Integer;

    .line 10
    .line 11
    iget v1, v0, Ln0;->m:I

    .line 12
    .line 13
    or-int/lit8 v1, v1, 0x1

    .line 14
    .line 15
    invoke-static {v1}, Lk7;->j(I)I

    .line 16
    .line 17
    .line 18
    move-result v13

    .line 19
    iget v1, v0, Ln0;->n:I

    .line 20
    .line 21
    invoke-static {v1}, Lk7;->j(I)I

    .line 22
    .line 23
    .line 24
    move-result v14

    .line 25
    iget v1, v0, Ln0;->a:I

    .line 26
    .line 27
    move v2, v1

    .line 28
    iget v1, v0, Ln0;->b:I

    .line 29
    .line 30
    move v3, v2

    .line 31
    iget v2, v0, Ln0;->c:I

    .line 32
    .line 33
    move v4, v3

    .line 34
    iget v3, v0, Ln0;->d:I

    .line 35
    .line 36
    move v5, v4

    .line 37
    iget v4, v0, Ln0;->e:I

    .line 38
    .line 39
    move v6, v5

    .line 40
    iget v5, v0, Ln0;->f:I

    .line 41
    .line 42
    move v7, v6

    .line 43
    iget v6, v0, Ln0;->g:I

    .line 44
    .line 45
    move v8, v7

    .line 46
    iget v7, v0, Ln0;->h:I

    .line 47
    .line 48
    move v9, v8

    .line 49
    iget v8, v0, Ln0;->i:I

    .line 50
    .line 51
    move v10, v9

    .line 52
    iget v9, v0, Ln0;->j:I

    .line 53
    .line 54
    move v11, v10

    .line 55
    iget v10, v0, Ln0;->k:I

    .line 56
    .line 57
    iget v0, v0, Ln0;->l:I

    .line 58
    .line 59
    move v15, v11

    .line 60
    move v11, v0

    .line 61
    move v0, v15

    .line 62
    invoke-static/range {v0 .. v14}, Lfx/kotlin/compose/ComposeKt;->Twelve(IIIIIIIIIIIILu0;II)V

    .line 63
    .line 64
    .line 65
    sget-object v0, Ld1;->k:Ld1;

    .line 66
    .line 67
    return-object v0
.end method
