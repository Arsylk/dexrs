.class public final Lfx/r8test/NonConstMergedCont;
.super Lkotlin/coroutines/jvm/internal/ContinuationImpl;

# R8 horizontal-merge class id field, but created with a non-constant parameter id -> must be refused.
.field public final synthetic $r8$classId:B
.field public label:I
.field public result:Ljava/lang/Object;

.method public synthetic constructor <init>(Lkotlin/coroutines/Continuation;B)V
    .registers 3
    iput-byte p2, p0, Lfx/r8test/NonConstMergedCont;->$r8$classId:B
    invoke-direct {p0, p1}, Lkotlin/coroutines/jvm/internal/ContinuationImpl;-><init>(Lkotlin/coroutines/Continuation;)V
    return-void
.end method

.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4
    iget-byte v0, p0, Lfx/r8test/NonConstMergedCont;->$r8$classId:B
    packed-switch v0, :pswitch_data_0
    iput-object p1, p0, Lfx/r8test/NonConstMergedCont;->result:Ljava/lang/Object;
    iget v1, p0, Lfx/r8test/NonConstMergedCont;->label:I
    const/high16 v0, -0x80000000
    or-int/2addr v1, v0
    iput v1, p0, Lfx/r8test/NonConstMergedCont;->label:I
    invoke-static {p0}, Lfx/r8test/MergedHost;->f2(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    move-result-object v0
    return-object v0
    :pswitch_0
    iput-object p1, p0, Lfx/r8test/NonConstMergedCont;->result:Ljava/lang/Object;
    iget v1, p0, Lfx/r8test/NonConstMergedCont;->label:I
    const/high16 v0, -0x80000000
    or-int/2addr v1, v0
    iput v1, p0, Lfx/r8test/NonConstMergedCont;->label:I
    invoke-static {p0}, Lfx/r8test/MergedHost;->f1(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    move-result-object v0
    return-object v0
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
